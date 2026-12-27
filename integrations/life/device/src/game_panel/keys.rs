//! Wejście G/M i jednorodne światła G13/G510. Wspólny silnik wykonuje
//! przypisania i pilnuje zwolnienia przycisków po odłączeniu.
use super::*;
use crate::gadget::FrameStatus;
use ngine_core::config::Rgb;

fn decode(pid: u16, packet: &[u8]) -> Option<(u32, Option<u8>)> {
    let (keys, bank) = match (pid, packet) {
        (G13, [1, _, _, lo, hi, top, bank, _]) => {
            (u32::from_le_bytes([*lo, *hi, *top & 63, 0]), bank >> 5)
        }
        (G510 | G510_AUDIO, [3, a, b, c, _]) => (u32::from_le_bytes([*a, *b, *c & 3, 0]), c >> 4),
        (G19 | G110, [2, a, b, _]) => (u32::from_le_bytes([*a, *b & 15, 0, 0]), b >> 4),
        (G105, [3, keys, bank]) => (u32::from(keys & 63), *bank),
        (G710, [3, keys, bank, _]) => (u32::from(keys & 63), bank >> 4),
        (V2, [2, keys, flags, _, _]) => (u32::from(keys & 63), (keys >> 6) | ((flags >> 3) & 4)),
        (G11 | G15, [2, _, _, _, _, _, b1, b2, b3]) => {
            let mut keys = 0u32;
            for n in 0..6 {
                keys |= u32::from((packet[n + 1] >> n) & 1) << n;
                keys |= u32::from((packet[n + 2] >> n) & 1) << (n + 6);
                if n < 5 {
                    keys |= u32::from((packet[n + 1] >> (n + 2)) & 1) << (n + 12);
                }
            }
            keys |= u32::from((b3 >> 6) & 1) << 17;
            (keys, (b1 & 1) | (b2 & 2) | (b3 & 4))
        }
        _ => return None,
    };
    Some((
        keys,
        match bank & 7 {
            1 => Some(0),
            2 => Some(1),
            4 => Some(2),
            _ => None,
        },
    ))
}

/// G110 has one red/blue mix control and a four-bit brightness channel.
fn red_blue(Rgb(r, _, b): Rgb) -> [u8; 5] {
    let mix = match r.cmp(&b) {
        std::cmp::Ordering::Equal => 128,
        std::cmp::Ordering::Greater => (128 * u16::from(b) / u16::from(r)) as u8,
        std::cmp::Ordering::Less => 255 - (127 * u16::from(r) / u16::from(b)) as u8,
    };
    [7, mix, 0, 0, r.max(b) >> 4]
}

pub struct Keys {
    board: Board,
    interfaces: Option<std::sync::Arc<[hid::Interface]>>,
    pending: Option<std::path::PathBuf>,
    first: bool,
    _hold: Option<hid::lent::Busy>,
    reader: Option<HidDevice>,
    rgb: Option<(HidDevice, Vec<u8>)>,
    last: Option<Rgb>,
    /// Stare przypisania F-klawiszy, jeśli dały się odczytać przed przejęciem.
    restore: Option<(HidDevice, Vec<u8>)>,
}

impl Keys {
    pub fn new(board: Board) -> Self {
        Self {
            board,
            interfaces: None,
            pending: None,
            first: true,
            _hold: None,
            reader: None,
            rgb: None,
            last: None,
            restore: None,
        }
    }
    pub fn from_scan(board: Board, interfaces: std::sync::Arc<[hid::Interface]>) -> Self {
        let mut keys = Self::new(board);
        keys.interfaces = Some(interfaces);
        keys
    }
    pub fn same_device(&self, board: &Board) -> bool {
        self.board.pid == board.pid && self.board.id == board.id
    }
    fn open(&self, kind: char, id: u8) -> Result<HidDevice, Error> {
        if let Some(scan) = &self.interfaces {
            self.board.open_among(kind, id, scan)
        } else {
            self.board.open(kind, id)
        }
    }
    fn map(&self) -> Option<(u8, usize)> {
        match self.board.pid {
            G105 => Some((8, 7)),
            G710 => Some((9, 13)),
            G510 | G510_AUDIO => Some((1, 19)),
            _ => None,
        }
    }
    fn map_path(&self) -> Result<std::path::PathBuf, Error> {
        let id = ngine_core::adapters::interface_key(&self.board.id);
        ngine_core::device::history::pending_reports_dir()
            .map(|dir| dir.join(format!("gamepanel-{id}.bin")))
            .map_err(|_| Error::Unavailable)
    }
    fn clear_map(&mut self) {
        if let Some(path) = self.pending.take() {
            let _ = std::fs::remove_file(path);
        }
    }
    fn recover_map(&mut self) -> Result<(), Error> {
        let Some((id, n)) = self.map() else {
            return Ok(());
        };
        let path = self.map_path()?;
        if !path.try_exists().map_err(|_| Error::Unavailable)? {
            return Ok(());
        }
        if std::fs::metadata(&path)
            .map_err(|_| Error::Unavailable)?
            .len()
            != n as u64
        {
            return Err(Error::UnexpectedReply);
        }
        let original = std::fs::read(&path).map_err(|_| Error::Unavailable)?;
        if original.len() != n || original[0] != id || !original[1..].iter().any(|b| *b != 0) {
            return Err(Error::UnexpectedReply);
        }
        let device = self.open('f', id)?;
        let current = report(&device, id, n)?;
        // Restore only if our diversion (all zeros) is still programmed.
        if current[1..].iter().all(|b| *b == 0) {
            hid::send(&device, &original, true).map_err(|_| Error::Unavailable)?;
        }
        self.pending = Some(path);
        self.clear_map();
        Ok(())
    }
    pub fn resume_lights(&mut self) {
        self.last = None;
    }
    pub fn enabled(&self) -> bool {
        self.reader.is_some()
    }

    pub fn input(&mut self, active: bool) -> Result<(), Error> {
        if self.first {
            self._hold = hid::lent::enter(&self.board.id).map_err(|_| Error::Unavailable)?;
            self.recover_map()?;
            self.first = false;
        }
        if self.enabled() == active && (active || self.restore.is_none()) {
            return Ok(());
        }
        if !active {
            self.reader = None;
            if let Some((device, original)) = self.restore.as_ref() {
                hid::send(device, original, true).map_err(|_| Error::Unavailable)?;
                self.restore = None;
                self.clear_map();
            }
            return Ok(());
        }
        let id = match self.board.pid {
            G13 => 1,
            G11 | G15 | V2 | G19 | G110 => 2,
            _ => 3,
        };
        let reader = self.open('i', id)?;
        if let Some((key, n)) = self.map()
            && let Ok(device) = self.open('f', key)
            && let Ok(bytes) = report(&device, key, n)
            && bytes[1..].iter().any(|b| *b != 0)
        {
            // Store the exact pre-existing map, including customized F keys.
            // No diversion is sent unless the journal is durable.
            let path = self.map_path()?;
            let dir = path.parent().ok_or(Error::Unavailable)?;
            std::fs::create_dir_all(dir).map_err(|_| Error::Unavailable)?;
            let temp = path.with_extension(format!("{}.tmp", std::process::id()));
            {
                use std::io::Write;
                let mut file = std::fs::File::create_new(&temp).map_err(|_| Error::Unavailable)?;
                file.write_all(&bytes)
                    .and_then(|_| file.sync_all())
                    .map_err(|_| Error::Unavailable)?;
            }
            ngine_core::atomic_file::replace(temp, &path).map_err(|_| Error::Unavailable)?;
            self.pending = Some(path);
            let mut zero = vec![0; n];
            zero[0] = key;
            self.restore = Some((device, bytes));
            let (device, _) = self.restore.as_ref().unwrap();
            hid::send(device, &zero, true).map_err(|_| Error::Unavailable)?;
        }
        self.reader = Some(reader);
        Ok(())
    }

    pub fn next_event(&self, timeout: i32) -> Result<Option<(u32, Option<u8>)>, Error> {
        let Some(device) = self.reader.as_ref() else {
            return Ok(None);
        };
        let mut bytes = [0; 64];
        let n = device
            .read_timeout(&mut bytes, timeout)
            .map_err(|_| Error::Unavailable)?;
        Ok(decode(self.board.pid, &bytes[..n]))
    }

    fn send(&mut self, colour: Rgb) -> Result<(), Error> {
        let (id, n) = self.board.rgb().ok_or(Error::Unavailable)?;
        if self.rgb.is_none() {
            if self._hold.is_none() {
                self._hold = hid::lent::enter(&self.board.id).map_err(|_| Error::Unavailable)?;
            }
            let device = self.open('f', id)?;
            let previous = report(&device, id, n)?;
            if self.board.pid == G110 && (previous[2..4] != [0, 0] || previous[4] > 15) {
                return Err(Error::UnexpectedReply);
            }
            self.rgb = Some((device, previous));
        }
        let (device, _) = self.rgb.as_ref().unwrap();
        let data = if self.board.pid == G110 {
            red_blue(colour)
        } else {
            [id, colour.0, colour.1, colour.2, 0]
        };
        hid::send(device, &data[..n], true).map_err(|_| Error::Unavailable)?;
        self.last = Some(colour);
        Ok(())
    }

    pub fn show(&mut self, colour: Option<Rgb>) -> FrameStatus {
        if colour == self.last && (colour.is_some() || self.rgb.is_none()) {
            return FrameStatus::Unchanged;
        }
        let result = if let Some(rgb) = colour {
            self.send(rgb)
        } else {
            self.restore_lighting()
        };
        if result.is_ok() {
            FrameStatus::Sent
        } else {
            FrameStatus::NotShown
        }
    }

    fn restore_lighting(&mut self) -> Result<(), Error> {
        if let Some((device, original)) = self.rgb.as_ref() {
            hid::send(device, original, true).map_err(|_| Error::Unavailable)?;
        }
        self.rgb = None;
        self.last = None;
        Ok(())
    }
}
impl Drop for Keys {
    fn drop(&mut self) {
        if (self.reader.is_some() || self.restore.is_some() || self.rgb.is_some())
            && !conflict()
            && !ngine_core::openrgb::external_active()
        {
            let _ = self.input(false);
            let _ = self.restore_lighting();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn g510_keeps_the_same_settings_when_the_audio_pid_changes() {
        let a = Board::new(G510, "same".into()).unwrap();
        let b = Board::new(G510_AUDIO, "same".into()).unwrap();
        assert_eq!(a.gadget().id, b.gadget().id);
        let mut keys = Keys::new(a);
        assert!(!keys.same_device(&b));
        keys.last = Some(Rgb(4, 5, 6));
        keys.resume_lights();
        assert!(keys.last.is_none());
    }
    #[test]
    fn g19_and_g110_use_twelve_keys_and_three_banks() {
        for pid in [G19, G110] {
            let g = Board::new(pid, "panel".into()).unwrap().gadget();
            assert_eq!(g.buttons.len(), 12);
            assert_eq!(decode(pid, &[2, 1, 0xa8, 255]), Some((2049, Some(1))));
            assert_eq!(decode(pid, &[2, 0, 0x40, 64]), Some((0, Some(2))));
            assert_eq!(decode(pid, &[2, 0, 0x40]), None);
        }
        assert_eq!(red_blue(Rgb(255, 0, 0)), [7, 0, 0, 0, 15]);
        assert_eq!(red_blue(Rgb(0, 0, 64)), [7, 255, 0, 0, 4]);
        assert_eq!(red_blue(Rgb(128, 0, 128)), [7, 128, 0, 0, 8]);
        assert_eq!(red_blue(Rgb(0, 255, 0)), [7, 128, 0, 0, 0]);
    }
    #[test]
    fn g_keys_are_not_lcd_buttons_joystick_switches_or_bank_selectors() {
        assert_eq!(
            decode(G13, &[1, 255, 255, 1, 0, 0xa0, 0x40, 2]),
            Some((1 | (1 << 21), Some(1)))
        );
        assert_eq!(decode(V2, &[2, 0x42, 0x80, 0, 0]), Some((2, Some(0))));
        assert_eq!(
            decode(G15, &[2, 1, 0, 0, 0, 0, 0, 2, 64]),
            Some((1 | (1 << 17), Some(1)))
        );
        assert_eq!(
            decode(G510_AUDIO, &[3, 1, 1, 0x42, 31]),
            Some((257 | (1 << 17), Some(2)))
        );
        assert_eq!(decode(G710, &[3, 63, 0x10, 0]), Some((63, Some(0))));
        assert_eq!(decode(G105, &[3, 12, 4]), Some((12, Some(2))));
        assert!(decode(G105, &[3, 1, 0, 0]).is_none());
    }
}
