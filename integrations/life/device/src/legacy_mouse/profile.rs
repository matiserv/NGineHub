//! Strony HID++ 1.0 mają po 256 słów. Sprawdzamy sumę kontrolną przed
//! użyciem adresu. Nie pobieramy stron wskazywanych przez makra.
use super::{Error, G9, Port, Settings, dpi, t};
use ngine_core::device::{Origin, Profiles, Storage};

fn checksum(data: &[u8]) -> u16 {
    let mut crc = 0xffffu16;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            let mask = if crc & 0x8000 != 0 { 0x1021 } else { 0 };
            crc = (crc << 1) ^ mask;
        }
    }
    crc
}

fn page(usb: &mut dyn Port, id: u8) -> Result<[u8; 512], Error> {
    if !(1..=31).contains(&id) {
        return Err(Error::UnexpectedReply);
    }
    let mut bytes = [0; 512];
    for (index, block) in bytes.as_chunks_mut::<16>().0.iter_mut().enumerate() {
        let data = usb.get(true, 0xa2, id, (index * 8) as u8)?;
        if data.len() != 16 {
            return Err(Error::UnexpectedReply);
        }
        block.copy_from_slice(&data);
    }
    if checksum(&bytes[..510]).to_be_bytes() != bytes[510..] {
        return Err(Error::UnexpectedReply);
    }
    Ok(bytes)
}

fn describe(pid: u16, page: &[u8; 512]) -> String {
    let (start, width, rate) = match pid {
        G9 => (4, 3, page[22]),
        0xc06b | 0xc07c => (0, 4, page[24]),
        _ => (4, 6, page[38]),
    };
    let values = page[start..]
        .chunks_exact(width)
        .take(5)
        .filter_map(|data| {
            let (x, y) = match width {
                6 => (
                    u16::from_be_bytes([data[0], data[1]]),
                    u16::from_be_bytes([data[2], data[3]]),
                ),
                4 => (u16::from(data[0]), u16::from(data[1])),
                _ => (u16::from(data[0]), u16::from(data[0])),
            };
            let x = dpi(pid, x)?;
            Some(match dpi(pid, y) {
                Some(y) if x != y => format!("{x}×{y}"),
                _ => x.to_string(),
            })
        })
        .collect::<Vec<_>>();
    let mut text = if values.is_empty() {
        "—".to_owned()
    } else {
        format!("{} DPI", values.join(" / "))
    };
    if (1..=8).contains(&rate) {
        text.push_str(&format!(" · {} Hz", 1000 / u16::from(rate)))
    }
    text
}

fn action(binding: &[u8]) -> Option<String> {
    let &[kind, a, b] = binding else { return None };
    let code = u16::from_le_bytes([a, b]);
    let text = match kind {
        0x81 if code.is_power_of_two() => {
            let other = code.trailing_zeros() + 1;
            return Some(t!("life.button.number"));
        }
        0x82 => return Some(format!("HID 07:{b:02X} + {a:02X}")),
        0x83 => match code {
            1 => t!("life.memory.scroll_left"),
            2 => t!("life.memory.scroll_right"),
            3 => t!("life.memory.battery"),
            4 => t!("life.dpi.up"),
            5 => t!("life.dpi.next"),
            8 => t!("life.dpi.down"),
            9 => return Some("DPI ↶".into()),
            0x10 => t!("life.memory.next"),
            0x11 | 0x21 => t!("life.memory.cycle"),
            0x20 => t!("life.memory.previous"),
            _ => return None,
        },
        0x84 => return Some(format!("HID 0C:{a:02X}{b:02X}")),
        0x8f => t!("life.memory.none"),
        _ => return None,
    };
    Some(text.into())
}

fn describe_buttons(pid: u16, page: &[u8; 512], state: &mut Settings) {
    let range = match pid {
        G9 => 23..53,
        0xc06b | 0xc07c => 35..74,
        _ => 39..78,
    };
    for (n, binding) in page[range].as_chunks::<3>().0.iter().enumerate() {
        if let Some(value) = action(binding) {
            let other = n + 1;
            state.details.push((t!("life.button.number"), value));
        }
    }
}

pub(super) fn append(link: &mut dyn Port, pid: u16, state: &mut Settings) {
    let Ok(active) = link.get(false, 0x0f, 0, 0) else {
        return;
    };
    let label = t!("device.profile");
    match active.as_slice() {
        [0xee, ..] => state.details.push((label.into(), "EEPROM".into())),
        [0xff, ..] => state
            .details
            .push((label.into(), t!("life.buttons.default").into())),
        [0 | 1, _, _, ..] => (),
        _ => return,
    }
    let Ok(directory) = page(link, 1) else { return };
    let count = if matches!(pid, 0xc068 | 0xc24e) { 1 } else { 5 };
    let mut visited = [false; 32];
    let mut verified = 0;
    let mut current = None;
    let mut complete = true;
    for (index, row) in directory.as_chunks::<3>().0.iter().take(count).enumerate() {
        let id = row[0];
        if id == 255 {
            break;
        }
        if !(2..=31).contains(&id) || row[1] != 0 || visited[usize::from(id)] {
            complete = false;
            continue;
        }
        visited[usize::from(id)] = true;
        let selected = match active.as_slice() {
            [0, n, ..] => index == usize::from(*n),
            [1, where_, 0, ..] => id == *where_,
            _ => false,
        };
        let marker = if selected { " •" } else { "" };
        let Ok(bytes) = page(link, id) else { return };
        verified += 1;
        state.details.push((
            format!("{label} {}{marker}", index + 1),
            describe(pid, &bytes),
        ));
        if selected {
            state.physical_profile = Some(u16::from(id));
            current = Some((index as u8 + 1, bytes));
        }
    }
    if let Some((active, bytes)) = current {
        describe_buttons(pid, &bytes, state);
        if complete && verified > 1 {
            state.profiles = Some(Profiles {
                active,
                count: verified,
            });
        }
    }
}

/// Only change the active index. No EEPROM or profile page writes.
pub(super) fn select(
    link: &mut dyn Port,
    pid: u16,
    shown: Option<&Settings>,
    number: u8,
) -> Result<(), Error> {
    if !matches!(pid, G9 | 0xc066 | 0xc249 | 0xc06b | 0xc07c) {
        return Err(Error::Unavailable);
    }
    let mut state = Settings::new(Storage::UntilReconnected, Origin::Device);
    append(link, pid, &mut state);
    let list = state.profiles.ok_or(Error::Unavailable)?;
    if shown.is_some_and(|s| {
        s.profiles != state.profiles || s.physical_profile != state.physical_profile
    }) {
        return Err(Error::ChangedMeanwhile);
    }
    if !(1..=list.count).contains(&number) {
        return Err(Error::EmptyProfile);
    }
    if list.active != number {
        link.request(&[16, 0, 0x80, 0x0f, 0, number - 1, 0])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake {
        selected: Option<u8>,
        directory: [u8; 512],
        profile: [u8; 512],
    }
    impl Port for Fake {
        fn request(&mut self, frame: &[u8]) -> Result<Vec<u8>, Error> {
            match frame {
                [16, 0, 128, 15, 0, index, 0] => {
                    self.selected = Some(*index);
                    Ok(vec![0; 3])
                }
                [16, 0, 129, 15, 0, 0, 0] => {
                    Ok(self.selected.map_or(vec![1, 4, 0], |n| vec![0, n, 0]))
                }
                [16, 0, 131, 162, id @ (1 | 4 | 5), w, 0] => {
                    let bytes = if *id == 1 {
                        &self.directory
                    } else {
                        &self.profile
                    };
                    let start = usize::from(*w) * 2;
                    Ok(bytes[start..start + 16].to_vec())
                }
                _ => panic!("forbidden register"),
            }
        }
    }
    #[test]
    fn directory_is_validated_and_profile_codes_use_big_endian() {
        use ngine_core::device::{Origin, Storage};
        let mut f = Fake {
            selected: None,
            directory: [255; 512],
            profile: [0; 512],
        };
        f.directory[..3].copy_from_slice(&[4, 0, 1]);
        f.profile[4..8].copy_from_slice(&[0, 16, 0, 20]);
        f.profile[38] = 2;
        for page in [&mut f.directory, &mut f.profile] {
            let sum = checksum(&page[..510]);
            page[510..].copy_from_slice(&sum.to_be_bytes());
        }
        let mut s = Settings::new(Storage::UntilReconnected, Origin::Device);
        append(&mut f, 0xc24e, &mut s);
        assert_eq!(s.physical_profile, Some(4));
        assert_eq!(s.details[0].1, "800×1000 DPI · 500 Hz");
        f.directory[0] = 0;
        s.details.clear();
        append(&mut f, 0xc24e, &mut s);
        assert!(s.details.is_empty());
    }
    #[test]
    fn select_only_contiguous_verified_profiles_with_zero_based_index() {
        let mut f = Fake {
            directory: [255; 512],
            profile: [0; 512],
            selected: None,
        };
        f.directory[..6].copy_from_slice(&[4, 0, 0, 5, 0, 0]);
        f.profile[35..38].copy_from_slice(&[0x83, 4, 0]);
        for page in [&mut f.directory, &mut f.profile] {
            let sum = checksum(&page[..510]);
            page[510..].copy_from_slice(&sum.to_be_bytes());
        }
        let mut s = Settings::new(Storage::UntilReconnected, Origin::Device);
        append(&mut f, 0xc07c, &mut s);
        assert_eq!(
            s.profiles,
            Some(Profiles {
                active: 1,
                count: 2
            })
        );
        assert_eq!(s.details.last().unwrap().1, t!("life.dpi.up"));
        assert!(select(&mut f, 0xc07c, None, 0).is_err());
        assert!(select(&mut f, 0xc07c, None, 3).is_err());
        assert!(select(&mut f, 0xc24e, None, 1).is_err());
        assert!(f.selected.is_none());
        select(&mut f, 0xc07c, Some(&s), 2).unwrap();
        assert_eq!(f.selected, Some(1));
        assert!(select(&mut f, 0xc07c, Some(&s), 1).is_err());
        f.profile[0] ^= 1;
        assert!(select(&mut f, 0xc07c, None, 1).is_err());
        assert_eq!(f.selected, Some(1));
        assert_eq!(action(&[0x84, 0x01, 0x23]).as_deref(), Some("HID 0C:0123"));
        assert!(action(&[4, 0, 0]).is_none());
    }
}
