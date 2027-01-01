//! 0F jest osobnym poleceniem od 09 (mapa w konfiguratorze producenta).
//! Dopiero po próbie odłączenia odblokowujemy powtarzanie 0F. W pętli
//! nie wolno wybierać efektu ani zapisywać mapy w pamięci.

use super::{Board, Model, check_model, layout::CELLS, read_lighting, shows_keys};
use crate::protocols::{
    port::Port,
    retention::{self, Sessions},
};
use ngine_core::{config::Rgb, device::Error, lights::Shape};

const COLOURS: u8 = 0x0f;
const PAYLOAD: usize = 54;

static SESSIONS: Sessions<Board> = Sessions::new();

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

/// Klawiatura nie oddaje kolorów, więc wynik próby ocenia użytkownik.
impl retention::Board for Board {
    const NAME: &'static str = "Witmod 0416:C345";
    const USB: (u16, u16) = (0x0416, 0xc345);
    const SHARED_WITH_OPENRGB: bool = true;

    fn sessions() -> &'static Sessions<Self> {
        &SESSIONS
    }

    fn identify(port: &mut dyn Port) -> Result<Self, Error> {
        check_model(port)
    }

    fn is_ready(&self, port: &mut dyn Port) -> Result<bool, Error> {
        Ok(shows_keys(&read_lighting(port)?))
    }

    fn details(&self) -> String {
        format!(
            "{} · {} · {}",
            self.model.name(),
            self.model.code,
            self.version
        )
    }

    fn shape(&self) -> Shape {
        self.model.shape()
    }

    fn show(&self, port: &mut dyn Port, colours: &[Rgb], _: Option<&[Rgb]>) -> Result<(), Error> {
        send_frame(port, self.model, colours)
    }
}
