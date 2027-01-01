//! VERSA PRO WIRELESS. Stage selection is live until Store. Switch only the
//! active index, preserving both axes and every slot in the device profile.
use super::{
    Command, DPI_STEP, Error, HIGHEST_DPI, PROFILES, Port, STAGES, UsbInstance, ask, link,
};
use ngine_core::dpi_shift::Source;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, Weak},
};

#[derive(Debug)]
pub(super) struct Active {
    profile: u8,
    previous: u8,
    selected: u8,
    dpi: u16,
}

// All accesses to one instance, including normal panel saves, are serialized
// by link::in_turn. A weak marker cannot hold an unplugged session alive.
static ACTIVE: LazyLock<Mutex<HashMap<String, Weak<Active>>>> = LazyLock::new(Mutex::default);

pub(crate) fn source(usb: UsbInstance) -> Source {
    Source::new(DPI_STEP as u16..=HIGHEST_DPI as u16, move |dpi, held| {
        let mut port = link::open(&usb)?;
        let Some(active) = link::in_turn(&usb.id, || {
            link::forget(&mut port)?;
            press(&mut port, &usb.id, dpi, || held.down())
        })?
        else {
            return Ok(());
        };
        if held.wait() {
            link::in_turn(&usb.id, || {
                link::forget(&mut port)?;
                finish(&mut port, &usb.id, Some(&active))
            })?;
        }
        Ok(())
    })
}

fn level(port: &mut dyn Port, stage: u8) -> Result<Option<u16>, Error> {
    let reply = link::ask(port, Command::Dpi, &[stage])?;
    let [index, xh, xl, yh, yl, ..] = reply[..] else {
        return Err(Error::UnexpectedReply);
    };
    if index != stage {
        return Err(Error::UnexpectedReply);
    }
    let dpi = u32::from(u16::from_be_bytes([xh, xl])) * DPI_STEP;
    Ok(([xh, xl] == [yh, yl] && (DPI_STEP..=HIGHEST_DPI).contains(&dpi)).then_some(dpi as u16))
}

fn current(port: &mut dyn Port) -> Result<(u8, u8), Error> {
    let profile = ask(port, Command::Profile)?;
    let stage = ask(port, Command::Stage)?;
    if !(1..=PROFILES).contains(&profile) || !(1..=STAGES).contains(&stage) {
        return Err(Error::UnexpectedReply);
    }
    Ok((profile, stage))
}

fn select(port: &mut dyn Port, profile: u8, stage: u8) -> Result<(), Error> {
    let sent = link::send(port, Command::Stage, &[stage]);
    if current(port)? != (profile, stage) {
        return sent.and(Err(Error::NotConfirmed));
    }
    Ok(())
}

pub(super) fn press(
    port: &mut dyn Port,
    id: &str,
    target: u16,
    held: impl Fn() -> bool,
) -> Result<Option<Arc<Active>>, Error> {
    if !held() {
        return Ok(None);
    }
    let (profile, previous) = current(port)?;
    let mut nearest = None;
    for stage in 1..=STAGES {
        if !held() {
            return Ok(None);
        }
        let Some(dpi) = level(port, stage)? else {
            continue;
        };
        let entry = (dpi.abs_diff(target), stage, dpi);
        if nearest.is_none_or(|old| entry < old) {
            nearest = Some(entry);
            if dpi == target {
                break;
            }
        }
    }
    let (_, selected, dpi) = nearest.ok_or(Error::Unavailable)?;
    if previous == selected || current(port)? != (profile, previous) || !held() {
        return Ok(None);
    }
    select(port, profile, selected)?;
    let active = Arc::new(Active {
        profile,
        previous,
        selected,
        dpi,
    });
    let mut map = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    map.retain(|_, token| token.strong_count() > 0);
    map.insert(id.to_ascii_lowercase(), Arc::downgrade(&active));
    Ok(Some(active))
}

pub(super) fn before_save(port: &mut dyn Port, id: &str) -> Result<(), Error> {
    finish(port, id, None)
}

fn finish(port: &mut dyn Port, id: &str, owner: Option<&Arc<Active>>) -> Result<(), Error> {
    let id = id.to_ascii_lowercase();
    let Some(active) = ACTIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .and_then(Weak::upgrade)
    else {
        return Ok(());
    };
    if owner.is_some_and(|expected| !Arc::ptr_eq(&active, expected)) {
        return Ok(());
    }
    if current(port)? == (active.profile, active.selected)
        && level(port, active.selected)? == Some(active.dpi)
    {
        select(port, active.profile, active.previous)?;
    }
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    Ok(())
}
