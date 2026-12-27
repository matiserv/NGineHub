//! 0F jest osobnym poleceniem od 09 (mapa w konfiguratorze producenta).
//! Dopiero po próbie odłączenia odblokowujemy powtarzanie 0F. W pętli
//! nie wolno wybierać efektu ani zapisywać mapy w pamięci.

use super::{Board, Model, Stage, check_model, layout::CELLS, read_lighting, session};
use crate::protocols::{HidPort, port::Port, turn};
use ngine_core::{
    config::Rgb,
    device::{self, Error},
    hid::Collection,
    layout::Element,
    lights::{self, Output, Shape},
    live::Frame,
    moment::Moment,
    openrgb,
};
use std::time::{Duration, Instant};

const COLOURS: u8 = 0x0f;
const PAYLOAD: usize = 54;

pub(super) fn send_frame(port: &mut dyn Port, model: Model, colours: &[Rgb]) -> Result<(), Error> {
    let mut image = [0; CELLS * 3];
    let mut colours = colours.iter();
    for (slot, _) in model.keys() {
        let &Rgb(r, g, b) = colours.next().ok_or(Error::UnexpectedReply)?;
        image[slot * 3..][..3].copy_from_slice(&[r, g, b]);
    }
    if colours.next().is_some() {
        return Err(Error::UnexpectedReply);
    }
    for (n, data) in image.chunks(PAYLOAD).enumerate() {
        let mut report = [0; super::REPORT_SIZE];
        report[..super::DATA].copy_from_slice(&[
            super::REPORT,
            COLOURS,
            0,
            0,
            n as u8,
            data.len() as u8,
        ]);
        report[super::DATA..][..data.len()].copy_from_slice(data);
        port.send_output(&report)?;
    }
    port.pause(super::WRITE_DELAY);
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Inspect,
    Sample,
    Apply,
    Confirm,
    Stop,
}

/// Każde otwarcie sprawdza model na tym samym uchwycie, na którym pójdą kolory.
fn inspect(port: &mut dyn Port, id: &str) -> Result<Board, Error> {
    let board = check_model(port)?;
    session::observe(id, &board, &read_lighting(port)?);
    Ok(board)
}

fn sample(model: Model) -> Vec<Rgb> {
    model
        .keys()
        .map(|(_, hid)| match hid {
            41 => Rgb(255, 0, 0),
            44 => Rgb(0, 255, 0),
            79 => Rgb(0, 0, 255),
            _ => Rgb::default(),
        })
        .collect()
}

pub(crate) fn run(place: Collection, id: &str, action: Action) -> Result<(), Error> {
    let _exclusive = device::exclusive(id)?;
    let _turn = turn();
    if action == Action::Stop {
        let board = session::state(id).ok_or(Error::Unavailable)?.board;
        return session::change(id, &board, Stage::Manual);
    }
    if openrgb::external_active() {
        return Err(Error::Unavailable);
    }
    let mut port = HidPort(place.open(id)?);
    let before = session::state(id);
    let board = inspect(&mut port, id)?;
    if action == Action::Inspect {
        return Ok(());
    }
    if before.is_none_or(|s| s.board != board) {
        return Err(Error::OtherModel);
    }
    let state = session::state(id).ok_or(Error::Unavailable)?;
    if !state.ready || state.live() {
        return Err(Error::ChangedMeanwhile);
    }
    match action {
        Action::Sample => {
            send_frame(&mut port, board.model, &sample(board.model))?;
            session::change(id, &board, Stage::SampleSent)
        }
        Action::Apply => {
            let key = lights::key(Element::Keyboard, id);
            let look = lights::load(&key).map_err(|_| Error::LightingUnavailable)?;
            let frame = lights::paint(&Moment::default(), Element::Keyboard, &board.shape(), &look)
                .ok_or(Error::LightingUnavailable)?;
            let mapping = lights::channels::current().mapping(Element::Keyboard, &key);
            session::change(id, &board, Stage::Manual)?;
            send_frame(&mut port, board.model, &mapping.frame(&frame).zones)
        }
        Action::Confirm => session::change(id, &board, Stage::Verified),
        Action::Inspect | Action::Stop => unreachable!(),
    }
}

pub(crate) fn open(place: Collection, id: &str) -> Option<(Shape, Box<dyn Output>)> {
    let board = session::state(id)?.board;
    Some((
        board.shape(),
        Box::new(Live {
            board,
            place,
            id: id.into(),
            port: None,
        }),
    ))
}

struct Live {
    board: Board,
    place: Collection,
    id: String,
    port: Option<(HidPort, Instant)>,
}

impl Output for Live {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let _turn = turn();
        let granted = || session::granted(&self.id, &self.board);
        if openrgb::external_active() {
            self.port = None;
            return Err(Error::Unavailable);
        }
        if !granted() {
            self.port = None;
            return Err(Error::ChangedMeanwhile);
        }
        if self.port.is_none() {
            let mut port = HidPort(self.place.open(&self.id)?);
            if inspect(&mut port, &self.id)? != self.board || !granted() {
                return Err(Error::ChangedMeanwhile);
            }
            self.port = Some((port, Instant::now()));
        }
        let (port, last) = self.port.as_mut().unwrap();
        // Zmiana efektu skrótem na klawiaturze oddaje jej sterowanie.
        if last.elapsed() >= Duration::from_secs(2) {
            session::observe(&self.id, &self.board, &read_lighting(port)?);
            *last = Instant::now();
            if !granted() {
                self.port = None;
                return Err(Error::ChangedMeanwhile);
            }
        }
        send_frame(port, self.board.model, &frame.zones)
    }

    fn release(&mut self) -> Result<(), Error> {
        self.port = None;
        Ok(())
    }

    fn pause(&self) -> Duration {
        Duration::from_millis(50)
    }
}
