//! Zgoda na ciągłą transmisję dotyczy jednej sztuki i jednej wersji firmware.
//! Nie zapisujemy jej na dysku. Bez numeru seryjnego ten sam port po restarcie
//! może oznaczać inną klawiaturę.

use super::{Board, Lighting, PER_KEY, field};
use ngine_core::{adapters::UsbDescription, device::Error, trace};
use std::{
    collections::BTreeMap,
    sync::{Mutex, MutexGuard},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    #[default]
    Manual,
    SampleSent,
    Unplugged,
    Verified,
}

#[derive(Clone)]
pub(crate) struct State {
    pub board: Board,
    pub stage: Stage,
    pub ready: bool,
}

impl State {
    pub fn live(&self) -> bool {
        self.ready && self.stage == Stage::Verified
    }

    fn unplug(&mut self) {
        self.ready = false;
        if self.stage == Stage::SampleSent {
            self.stage = Stage::Unplugged;
        }
    }

    fn verify(&mut self) -> Result<(), Error> {
        if !self.ready || self.stage != Stage::Unplugged {
            return Err(Error::ChangedMeanwhile);
        }
        self.stage = Stage::Verified;
        Ok(())
    }
}

fn sessions() -> MutexGuard<'static, BTreeMap<String, State>> {
    static DEVICES: Mutex<BTreeMap<String, State>> = Mutex::new(BTreeMap::new());
    DEVICES.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn state(id: &str) -> Option<State> {
    sessions().get(id).cloned()
}

pub(super) fn granted(id: &str, board: &Board) -> bool {
    sessions()
        .get(id)
        .is_some_and(|s| s.board == *board && s.live())
}

/// Skan opisów USB nie rozmawia z urządzeniem.
pub(crate) fn disconnected(devices: &[UsbDescription]) {
    sessions().retain(|id, state| {
        if devices
            .iter()
            .any(|d| d.usb.id == *id && (d.usb.vid, d.usb.pid) == (0x0416, 0xc345))
        {
            return true;
        }
        state.unplug();
        state.stage == Stage::Unplugged
    });
}

pub(super) fn observe(id: &str, board: &Board, effect: &Lighting) {
    let mut known = sessions();
    let ready = effect[field::EFFECT] == PER_KEY && effect[field::BRIGHTNESS] > 0;
    if let Some(state) = known.get_mut(id)
        && state.board == *board
    {
        state.ready = ready;
        if !ready && state.stage != Stage::Unplugged {
            state.stage = Stage::Manual;
        }
        return;
    }
    trace::note(
        "dark",
        format_args!(
            "Witmod 0416:C345 · {} · effect {} · level {}",
            board.details(),
            effect[field::EFFECT],
            effect[field::BRIGHTNESS]
        ),
    );
    known.insert(
        id.to_owned(),
        State {
            board: board.clone(),
            stage: Stage::Manual,
            ready,
        },
    );
}

pub(super) fn change(id: &str, board: &Board, stage: Stage) -> Result<(), Error> {
    let mut known = sessions();
    let state = known
        .get_mut(id)
        .filter(|s| s.board == *board)
        .ok_or(Error::ChangedMeanwhile)?;
    if stage == Stage::Verified {
        state.verify()?;
    } else {
        state.stage = stage;
    }
    trace::note(
        "dark",
        format_args!("Witmod {}: {stage:?}", board.model.code),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_needs_a_sample_power_cycle_same_model_and_user_confirmation() {
        let board = Board::parse(b"2M252,01,KB,JC,GK8120SKRGB,V1.04.04").unwrap();
        let other = Board::parse(b"2M252,01,KB,JC,GK8120SKRGB,V1.04.05").unwrap();
        let mut effect = [0; super::super::EFFECT_SIZE];
        effect[0] = PER_KEY;
        effect[1] = 4;
        let id = "gate";
        observe(id, &board, &effect);
        assert!(change(id, &board, Stage::Verified).is_err());
        change(id, &board, Stage::SampleSent).unwrap();
        assert!(change(id, &board, Stage::Verified).is_err());
        sessions().get_mut(id).unwrap().unplug();
        assert!(change(id, &board, Stage::Verified).is_err());
        observe(id, &board, &effect);
        assert!(!granted(id, &board));
        assert!(change(id, &other, Stage::Verified).is_err());
        change(id, &board, Stage::Verified).unwrap();
        assert!(granted(id, &board));
        assert!(!granted(id, &other));
        assert!(!granted("other", &board));
        effect[0] = 3;
        observe(id, &board, &effect);
        assert!(!granted(id, &board));
        effect[0] = PER_KEY;
        observe(id, &board, &effect);
        assert!(!granted(id, &board));
        change(id, &board, Stage::SampleSent).unwrap();
        sessions().get_mut(id).unwrap().unplug();
        observe(id, &other, &effect);
        assert!(change(id, &other, Stage::Verified).is_err());
    }
}
