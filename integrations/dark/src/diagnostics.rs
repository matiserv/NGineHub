//! Możliwości podświetlenia z opisu USB odczytanego już dla strony urządzenia.
//! Stan testu pochodzi z bieżącej sesji protokołu.
use ngine_core::{
    adapters::{UsbDescription, UsbInstance},
    device::Error,
};
use ngine_ui::extras::{RgbAction, RgbCheck, RgbDetails, RgbStage};
use std::sync::Mutex;

use super::{
    Keyboard, gamma, gamma_place,
    retention::{self, Action, Stage},
    witmod, witmod_place,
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
    let check = board.keyboard.check(id);
    let stage = board.keyboard.needs_check().then(|| {
        match check
            .as_ref()
            .filter(|check| check.ready)
            .map(|check| check.stage)
        {
            Some(Stage::Manual) => RgbStage::Manual,
            Some(Stage::SampleSent) => RgbStage::SampleSent,
            Some(Stage::Unplugged) => RgbStage::Unplugged,
            Some(Stage::Stored) => RgbStage::Stored,
            Some(Stage::Verified) => RgbStage::Verified,
            Some(Stage::Known) => RgbStage::Known,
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
        verify_map: witmod::has_unchecked_map(id),
        board: check.map(|check| check.details),
        // Gamma ma własne kolory klawiszy w ustawieniach, więc pojedyncza
        // klatka z komputera niczego by nie dodała.
        sends_once: board.keyboard.is_witmod(),
        stage,
    })
}

fn run(id: &str, action: RgbAction) -> Result<(), Error> {
    let (usb, is_witmod) = {
        let boards = BOARDS.lock().unwrap_or_else(|err| err.into_inner());
        let board = boards
            .iter()
            .find(|board| board.usb.id == id && board.keyboard.needs_check())
            .ok_or(Error::OtherModel)?;
        (board.usb.clone(), board.keyboard.is_witmod())
    };
    let command = match action {
        RgbAction::Inspect => Action::Inspect,
        RgbAction::Apply => Action::Apply,
        RgbAction::Sample => Action::Sample,
        RgbAction::Confirm => Action::Confirm,
        RgbAction::Stop => Action::Stop,
    };
    if is_witmod {
        retention::run::<witmod::Board>(witmod_place(&usb), id, command)
    } else {
        retention::run::<gamma::live::Board>(gamma_place(&usb), id, command)
    }
}
