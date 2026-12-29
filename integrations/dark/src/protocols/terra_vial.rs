//! Terra Nova i Terra Nostra z oprogramowaniem Vial (342D:E40B). Podświetlenie
//! obsługuje wspólny `QmkKeyboard`, a klawisze opisuje sama klawiatura.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use ngine_core::{
    device::{Connection, Error, Settings},
    protocols::qmk::{
        self, Firmware, Port, QmkKeyboard,
        keymap::{self, Identity},
        vial::Keys,
    },
    trace,
};

use super::bfg::is_key;

/// Klawisze poznane za pierwszym razem, razem z wersją i wariantem układu.
/// Bez tego klawisz mógłby zmienić nazwę po zmianie działania.
struct Known {
    version: (Identity, u32),
    keys: Arc<Keys>,
}

static KNOWN: Mutex<BTreeMap<String, Known>> = Mutex::new(BTreeMap::new());

pub struct TerraVial {
    vid: u16,
    pid: u16,
    instance: String,
    lights: QmkKeyboard,
}

fn keys(port: &mut dyn Port, instance: &str) -> Result<Arc<Keys>, Error> {
    let identity = keymap::identify(port, true)?;
    let version = (identity, keymap::layout_options(port)?);
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = known().get(instance).filter(|k| k.version == version) {
        return Ok(found.keys.clone());
    }
    let vial = identity.vial.ok_or(Error::OtherModel)?;
    let keys = Keys::find(port, vial, version.1)?.ok_or(Error::UnexpectedReply)?;
    let keys = Arc::new(keys);
    let entry = Known {
        version,
        keys: keys.clone(),
    };
    known().insert(instance.to_owned(), entry);
    Ok(keys)
}

impl TerraVial {
    pub fn new(vid: u16, pid: u16, instance: String) -> Self {
        Self {
            vid,
            pid,
            lights: QmkKeyboard::new(Firmware::Vial, vid, pid, instance.clone()),
            instance,
        }
    }

    fn talk<T>(&self, action: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        qmk::talk(self.vid, self.pid, &self.instance, action)
    }
}

impl Connection for TerraVial {
    fn read(&self) -> Result<Settings, Error> {
        let settings = self.lights.read()?;
        // Podświetlenie działa także wtedy, gdy opisu klawiszy nie da się odczytać.
        let with_keys = self.talk(|port| keys(port, &self.instance)?.read(port, settings.clone()));
        Ok(with_keys.unwrap_or_else(|error| {
            trace::note("dark", format_args!("Terra key map: {error:?}"));
            settings
        }))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let changed = after.changed_from(before);
        if changed.iter().any(is_key) {
            self.talk(|port| keys(port, &self.instance)?.write(port, before, after))?;
        }
        if changed.iter().any(|setting| !is_key(setting)) {
            self.lights.write(before, after)?;
        }
        self.read()?.confirm(before, after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{
        device::{Origin, Setting, Storage, Value},
        protocols::qmk::Report,
    };

    const DEFINITION: &[u8] =
        include_bytes!("../../../../core/runtime/testdata/vial-definition.xz");
    const SIZE: usize = 5 * 14;

    /// Klawiatura Vial 60% z dwiema warstwami.
    struct Fake {
        keymap: Vec<u16>,
        pages_read: usize,
        written: usize,
    }

    impl Port for Fake {
        fn exchange(&mut self, request: Report) -> Result<Report, Error> {
            let mut reply = request;
            let [layer, row, column] = [1, 2, 3].map(|n| usize::from(request[n]));
            let at = layer * SIZE + row * 14 + column;
            match request[..2] {
                [0xfe, 0] => {
                    reply.fill(0);
                    reply[0] = 6;
                    reply[4..12].fill(7);
                }
                [0xfe, 1] => {
                    reply[..4].copy_from_slice(&(DEFINITION.len() as u32).to_le_bytes());
                }
                [0xfe, 2] => {
                    self.pages_read += 1;
                    let page = usize::from(request[2]) * 32;
                    let bytes = &DEFINITION[page..DEFINITION.len().min(page + 32)];
                    reply[..bytes.len()].copy_from_slice(bytes);
                }
                // Vial pyta o blokadę klawiatury. Tu jest założona.
                [0xfe, 5] => reply[..2].copy_from_slice(&[0, 0]),
                [1, _] => reply[2] = 9,
                [2, 2] => reply[2..6].fill(0),
                [4, _] => reply[4..6].copy_from_slice(&self.keymap[at].to_be_bytes()),
                [5, _] => {
                    self.written += 1;
                    self.keymap[at] = u16::from_be_bytes([request[4], request[5]]);
                }
                [0x11, _] => reply[1] = 2,
                [0x12, _] => {
                    let start = usize::from(u16::from_be_bytes([request[1], request[2]]));
                    let bytes: Vec<_> = self.keymap.iter().flat_map(|c| c.to_be_bytes()).collect();
                    let length = usize::from(request[3]);
                    reply[4..4 + length].copy_from_slice(&bytes[start..start + length]);
                }
                _ => panic!("nieznane polecenie {request:02x?}"),
            }
            Ok(reply)
        }
    }

    #[test]
    fn keys_come_from_the_board_and_keep_their_names_after_a_change() {
        let mut keymap = vec![0; SIZE * 2];
        keymap[0] = 0x29;
        keymap[4 * 14 + 6] = 0x5221;
        keymap[SIZE + 1] = 0x3a;
        let mut port = Fake {
            keymap,
            pages_read: 0,
            written: 0,
        };
        let read = |port: &mut Fake| {
            let empty = Settings::new(Storage::Device, Origin::Device);
            keys(port, "terra-test").unwrap().read(port, empty).unwrap()
        };
        let before = read(&mut port);
        assert_eq!(before.number(Setting::FnKey(30)), Some(0x3a));
        let asked = port.pages_read;
        let mut after = before.clone();
        assert!(after.set(Setting::Key(0x29), Value::Number(0xe0)));
        let keys = keys(&mut port, "terra-test").unwrap();
        keys.write(&mut port, &before, &after).unwrap();
        assert_eq!(read(&mut port), after);
        assert_eq!((port.written, port.pages_read), (1, asked));
        assert!(asked > 0);
    }
}
