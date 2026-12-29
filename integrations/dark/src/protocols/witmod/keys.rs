//! Mapa klawiszy, makra i Snap Tap. Wpisy, których nie znamy (skróty i funkcje
//! firmware'u), wracają do klawiatury bez zmian.

use std::{sync::Arc, time::Duration};

use ngine_core::{
    device::Input,
    device::{Choice, Error, Setting, Settings},
    t, trace,
};

use super::{ask, ask_pages, layout::Model, send, send_page};
use crate::protocols::{
    entries::{self, Action, FN},
    macros::{Bank, Edit, Event, Macro, Repeat},
    onboard,
    pairs::{self, Pair, SnapTap},
    port::Port,
};

const KEYS: u8 = 0x18;
/// Warstwa zwykła i warstwa z klawiszem Fn.
const READ_LAYERS: [u8; 2] = [0x80, 0x82];
const WRITE_LAYERS: [u8; 2] = [0, 2];
const PAGE: usize = 56;
/// W warstwie Fn program producenta zawsze wpisuje tu funkcję firmware'u.
const RESERVED_ON_FN: usize = 101;

/// Pod indeksem makra zapis, a z najwyższym bitem odczyt.
const MACRO: u8 = 0x19;
const READ_MACRO: u8 = 0x80;
const MACRO_PAGE: usize = 58;
const MACRO_SIZE: usize = 256;
/// Tyle konfigurator czeka przed każdym makrem i po nim.
const MACRO_DELAY: Duration = Duration::from_millis(100);
/// Numer makra, sposób powtarzania, liczba bajtów kroków i liczba powtórzeń.
mod own_macro {
    pub const NUMBER: usize = 0;
    pub const REPEAT: usize = 1;
    pub const LENGTH: usize = 3;
    pub const TIMES: usize = 4;
    /// Kroki {klawisz, kierunek, pauza}, z pauzą od starszego bajtu.
    pub const STEPS: usize = 8;
    pub const PRESS: u8 = 0x10;
}
const BANK: Bank = Bank {
    count: 10,
    most: 62,
    times: 1..=255,
    shortest: 0,
    has_toggle: true,
    has_hold: true,
};

const SNAP_TAP: u8 = 0x24;
mod snap {
    pub const WRITE_PAIRS: u8 = 0;
    pub const READ_PAIRS: u8 = 1;
    pub const READ_SWITCH: u8 = 2;
    pub const WRITE_SWITCH: u8 = 3;
    pub const PAGE: usize = 40;
    /// Dwa raporty po dziesięć wpisów {1, rodzaj, klawisz, klawisz}.
    pub const PAIRS: usize = 20;
}

struct Layers([Vec<u8>; 2]);

fn controls(model: Model) -> impl Iterator<Item = (usize, usize, Setting)> {
    let keys = model.keys().filter(|&(_, code)| code != FN);
    keys.flat_map(|(slot, code)| {
        [
            (0, slot, Setting::Key(code)),
            (1, slot, Setting::FnKey(code)),
        ]
    })
    .filter(|&(layer, slot, _)| (layer, slot) != (1, RESERVED_ON_FN))
}

impl Layers {
    fn read(port: &mut dyn Port, model: Model) -> Result<Self, Error> {
        let slots = model.keys().map(|(slot, _)| slot + 1).max().unwrap_or(0);
        let mut layer = |index| {
            let table = ask_pages(port, KEYS, index, |_, length| (length, length < PAGE))?;
            let whole = table.len().is_multiple_of(4) && table.len() >= slots * 4;
            whole.then_some(table).ok_or(Error::UnexpectedReply)
        };
        Ok(Self([layer(READ_LAYERS[0])?, layer(READ_LAYERS[1])?]))
    }

    fn describe(&self, model: Model, settings: Settings, has_macros: bool) -> Settings {
        let options = actions(has_macros);
        controls(model).fold(settings, |settings, (layer, slot, setting)| {
            let current = entries::action(&self.0[layer], slot);
            settings.with(setting, Input::choice(current, &options))
        })
    }

    fn save(
        mut self,
        port: &mut dyn Port,
        model: Model,
        before: &Settings,
        after: &Settings,
    ) -> Result<(), Error> {
        let changed = after.changed_from(before);
        let mut touched = [false; 2];
        for (layer, slot, setting) in controls(model) {
            if changed.contains(&setting) {
                entries::assign(&mut self.0[layer], slot, setting, before, after)?;
                touched[layer] = true;
            }
        }
        for (layer, table) in self.0.iter().enumerate().filter(|(n, _)| touched[*n]) {
            for (number, page) in table.chunks(PAGE).enumerate() {
                send_page(port, KEYS, WRITE_LAYERS[layer], number as u8, page)?;
            }
        }
        Ok(())
    }
}

fn read_macro(port: &mut dyn Port, number: u8) -> Result<Vec<u8>, Error> {
    const LAST: u8 = (MACRO_SIZE.div_ceil(MACRO_PAGE) - 1) as u8;
    let index = READ_MACRO | (number - 1);
    let mut data = ask_pages(port, MACRO, index, |page, length| {
        (length, length < MACRO_PAGE || page == LAST)
    })?;
    if data.len() < own_macro::STEPS {
        return Err(Error::UnexpectedReply);
    }
    data.resize(MACRO_SIZE, 0);
    Ok(data)
}

/// `None`, gdy makro ma kroki, których nie znamy, np. przyciski myszy.
fn decode_macro(data: &[u8]) -> Option<Macro> {
    use own_macro::*;
    if data[..STEPS].iter().all(|&byte| byte == 0xff) {
        return Some(Macro {
            repeat: Some(Repeat::Once),
            events: Vec::new(),
        });
    }
    let repeat = match (data[REPEAT], [data[TIMES], data[TIMES + 1]]) {
        (0, _) => Repeat::Once,
        (1, times) => Repeat::Times(u16::from_be_bytes(times)),
        (2, _) => Repeat::Toggle,
        (3, _) => Repeat::Held,
        _ => return None,
    };
    let steps = data[STEPS..].as_chunks::<4>().0;
    let count = usize::from(data[LENGTH]) / 4;
    let events = steps.get(..count)?.iter().map(|&[code, kind, high, low]| {
        let known = onboard::is_key(code) && kind & !PRESS == 0;
        known.then_some(Event {
            code,
            is_press: kind == PRESS,
            pause: u16::from_be_bytes([high, low]),
        })
    });
    Some(Macro {
        repeat: Some(repeat),
        events: events.collect::<Option<_>>()?,
    })
}

fn save_macro(port: &mut dyn Port, edit: &Edit) -> Result<(), Error> {
    use own_macro::*;
    let mut data = read_macro(port, edit.number)?;
    if data[..STEPS].iter().all(|&byte| byte == 0xff) {
        data.fill(0);
    }
    data[NUMBER] = edit.number - 1;
    if let Some(repeat) = edit.repeat {
        let (mode, times) = match repeat {
            Repeat::Once => (0, 0),
            Repeat::Times(times) => (1, times),
            Repeat::Toggle => (2, 0),
            Repeat::Held => (3, 0),
        };
        data[REPEAT] = mode;
        data[TIMES..TIMES + 2].copy_from_slice(&times.to_be_bytes());
    }
    if let Some(events) = &edit.events {
        data[LENGTH] = (events.len() * 4) as u8;
        data[STEPS..].fill(0);
        let steps = data[STEPS..].as_chunks_mut::<4>().0;
        for (step, event) in steps.iter_mut().zip(events) {
            let [high, low] = event.pause.to_be_bytes();
            let direction = if event.is_press { PRESS } else { 0 };
            *step = [event.code, direction, high, low];
        }
    }
    port.pause(MACRO_DELAY);
    for (number, page) in data.chunks(MACRO_PAGE).enumerate() {
        send_page(port, MACRO, edit.number - 1, number as u8, page)?;
    }
    port.pause(MACRO_DELAY);
    Ok(())
}

/// Makra, które da się pokazać. `None`, gdy klawiatura ich nie oddaje.
fn read_macros(port: &mut dyn Port) -> Option<Vec<(u8, Macro)>> {
    let mut macros = Vec::new();
    for number in 1..=BANK.count {
        match read_macro(port, number) {
            Ok(data) => macros.extend(decode_macro(&data).map(|own| (number, own))),
            Err(error) => {
                trace::note("dark", format_args!("Witmod macros: {error:?}"));
                return None;
            }
        }
    }
    Some(macros)
}

fn read_snap_tap(port: &mut dyn Port) -> Result<SnapTap, Error> {
    let on = ask(port, SNAP_TAP, snap::READ_SWITCH)?[0];
    let list = ask_pages(port, SNAP_TAP, snap::READ_PAIRS, |number, _| {
        (snap::PAGE, number == 1)
    })?;
    if on > 1 {
        return Err(Error::UnexpectedReply);
    }
    let entries = list.as_chunks::<4>().0.iter();
    Ok(SnapTap {
        on: on == 1,
        pairs: entries
            .take_while(|entry| entry[2] != 0)
            .map(|&[_, kind, first, second]| Pair {
                kind,
                keys: [first, second],
            })
            .collect(),
    })
}

fn save_snap_tap(port: &mut dyn Port, snap: &SnapTap) -> Result<(), Error> {
    if snap.pairs.len() > snap::PAIRS {
        return Err(Error::Unavailable);
    }
    let mut list = [0; snap::PAIRS * 4];
    for (entry, pair) in list.as_chunks_mut::<4>().0.iter_mut().zip(&snap.pairs) {
        *entry = [1, pair.kind, pair.keys[0], pair.keys[1]];
    }
    for (number, page) in list.chunks(snap::PAGE).enumerate() {
        send_page(port, SNAP_TAP, snap::WRITE_PAIRS, number as u8, page)?;
    }
    send(port, SNAP_TAP, snap::WRITE_SWITCH, &[snap.on.into()])
}

/// Podświetlenie działało, zanim znaliśmy te polecenia, więc klawiatura, która
/// na nie nie odpowie, traci tylko tę część strony.
pub(super) fn describe(port: &mut dyn Port, model: Model, mut settings: Settings) -> Settings {
    match Layers::read(port, model) {
        Ok(layers) => {
            let macros = read_macros(port);
            settings = layers.describe(model, settings, macros.is_some());
            for (number, own) in macros.into_iter().flatten() {
                settings = BANK.describe(settings, number, &own);
            }
        }
        Err(error) => trace::note("dark", format_args!("Witmod key map: {error:?}")),
    }
    match read_snap_tap(port) {
        Ok(snap) => snap.describe(settings),
        Err(error) => {
            trace::note("dark", format_args!("Witmod Snap Tap: {error:?}"));
            settings
        }
    }
}

pub(super) fn reshape(stored: &Settings, changed: Setting, draft: Settings) -> Settings {
    BANK.reshape(changed, pairs::reshape(stored, changed, draft))
}

pub(super) fn macro_edits(
    port: &mut dyn Port,
    before: &Settings,
    after: &Settings,
) -> Result<Vec<Edit>, Error> {
    BANK.edits(before, after, |number| {
        read_macro(port, number).map(|data| decode_macro(&data))
    })
}

pub(super) fn save(
    port: &mut dyn Port,
    model: Model,
    before: &Settings,
    after: &Settings,
    edits: &[Edit],
) -> Result<(), Error> {
    let changed = after.changed_from(before);
    if changed
        .iter()
        .any(|setting| matches!(setting, Setting::Key(_) | Setting::FnKey(_)))
    {
        Layers::read(port, model)?.save(port, model, before, after)?;
    }
    if pairs::is_changed(&changed) {
        let mut snap = read_snap_tap(port)?;
        snap.apply(before, after)?;
        save_snap_tap(port, &snap)?;
    }
    edits.iter().try_for_each(|edit| save_macro(port, edit))
}

fn actions(has_macros: bool) -> Arc<[Choice]> {
    const fn media(code: u8) -> Action {
        [0x07, code, 0, 0]
    }
    const fn click(button: u8) -> Action {
        [0x12, 0, button, 0]
    }
    let macros = BANK.actions(|number| u32::from_be_bytes([0x10, 0, number - 1, 0]));
    let others = entries::choices(
        &[
            ([0; 4], t!("device.key.disabled")),
            (media(0x10), t!("device.key.volume_up")),
            (media(0x11), t!("device.key.volume_down")),
            (media(0x13), t!("device.key.play")),
            (media(0x14), t!("device.key.next")),
            (media(0x15), t!("device.key.previous")),
            (click(1), t!("device.key.left_click")),
            (click(2), t!("device.key.right_click")),
            (click(4), t!("device.key.middle_click")),
            (click(0x08), t!("device.mouse.back")),
            (click(0x10), t!("device.mouse.forward")),
        ],
        |code| [0, code, 0, 0],
    );
    let macros = macros.filter(|_| has_macros);
    others.iter().copied().chain(macros).collect()
}
