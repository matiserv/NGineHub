//! Możliwości podświetlenia z opisu USB odczytanego już dla strony urządzenia.
//! Stan testu pochodzi z bieżącej sesji protokołu.
use ngine_core::{
    adapters::{UsbDescription, UsbInstance},
    device::Error,
};
use ngine_ui::extras::{RgbAction, RgbCheck, RgbDetails, RgbStage};
use std::sync::Mutex;

use super::{
    Keyboard,
    witmod::{self, Action, Stage},
    witmod_place,
};

struct Board {
    usb: UsbInstance,
    keyboard: Keyboard,
}

static BOARDS: Mutex<Vec<Board>> = Mutex::new(Vec::new());

pub fn remember(devices: &[UsbDescription]) {
    let boards = devices
        .iter()
        .filter_map(|device| {
            Some(Board {
                keyboard: Keyboard::recognise(device)?,
                usb: device.usb.clone(),
            })
        })
        .collect();
    *BOARDS.lock().unwrap_or_else(|err| err.into_inner()) = boards;
}

pub const CHECK: RgbCheck = RgbCheck {
    vendor: "Dark Project",
    describe,
    run,
};

fn describe(id: &str) -> Option<RgbDetails> {
    let boards = BOARDS.lock().unwrap_or_else(|err| err.into_inner());
    let board = boards.iter().find(|board| board.usb.id == id)?;
    let supported = board.keyboard.is_witmod();
    let state = supported.then(|| witmod::state(id)).flatten();
    let stage = supported.then(|| {
        match state
            .as_ref()
            .filter(|state| state.ready)
            .map(|state| state.stage)
        {
            Some(Stage::Manual) => RgbStage::Manual,
            Some(Stage::SampleSent) => RgbStage::SampleSent,
            Some(Stage::Unplugged) => RgbStage::Unplugged,
            Some(Stage::Verified) => RgbStage::Verified,
            None => RgbStage::Inspect,
        }
    });
    Some(RgbDetails {
        description: format!(
            "USB {:04X}:{:04X} · {}",
            board.usb.vid,
            board.usb.pid,
            board.keyboard.note()
        ),
        board: state.as_ref().map(|state| state.board.details()),
        verify_map: state.is_some_and(|state| state.board.compact_or_iso()),
        stage,
    })
}

fn run(id: &str, action: RgbAction) -> Result<(), Error> {
    let place = {
        let boards = BOARDS.lock().unwrap_or_else(|err| err.into_inner());
        let board = boards
            .iter()
            .find(|board| board.usb.id == id && board.keyboard.is_witmod())
            .ok_or(Error::OtherModel)?;
        witmod_place(&board.usb)
    };
    let command = match action {
        RgbAction::Inspect => Action::Inspect,
        RgbAction::Apply => Action::Apply,
        RgbAction::Sample => Action::Sample,
        RgbAction::Confirm => Action::Confirm,
        RgbAction::Stop => Action::Stop,
    };
    witmod::run(place, id, command)
}
