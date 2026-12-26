//! Kontrolery OpenRGB jednej marki. Wątek działa, dopóki marka ma sprzęt, a gdy
//! nikt nie chce świecić, tylko sprawdza zapis.
use super::{
    Job, Status,
    lamp::{IDLE, Lamp, Painter},
};
use crate::{
    hardware::{Hardware, Identified, migration},
    openrgb::{Link, Roster, Sessions},
};
use ngine_core::{
    device::Error,
    lights::{Look, LooksCache, Output},
    live::Frame,
    openrgb::{ColorStream, Session},
};
use std::{
    collections::{HashMap, HashSet},
    io::ErrorKind,
    sync::{Arc, Mutex, Weak},
    thread,
    time::Duration,
};

struct Controlled {
    session: Arc<Session>,
    hardware: Hardware,
    target: Identified,
    stream: Option<ColorStream>,
}

impl Controlled {
    /// Po odłączeniu nie wolno podmienić urządzenia na inną sztukę tego samego
    /// modelu, nawet pod tą samą nazwą SDK.
    fn is_same_device(&self) -> bool {
        (self.hardware.instance)(&self.target.device) == self.target.instance
    }
}

impl Output for Controlled {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if self.stream.is_none() && !self.is_same_device() {
            return Err(Error::Unavailable);
        }
        let stream = match &mut self.stream {
            Some(stream) => stream,
            slot => {
                let stream = self.session.stream(&self.target.device);
                slot.insert(stream.map_err(|_| Error::Unavailable)?)
            }
        };
        stream.set_colors(&frame.zones).map_err(|why| {
            self.stream = None;
            match why.kind() {
                ErrorKind::ResourceBusy => Error::ChangedMeanwhile,
                _ => Error::Unavailable,
            }
        })
    }

    fn release(&mut self) -> Result<(), Error> {
        let result = match self.stream.take() {
            Some(stream) => stream.release(),
            // Zerwany strumień nie zdążył oddać świateł.
            None if !self.session.holds(&self.target.device) => Ok(()),
            None if self.is_same_device() => self.session.release(&self.target.device),
            None => return Err(Error::Unavailable),
        };
        result.map_err(|_| Error::Unavailable)
    }

    // Każda klatka to dwa zapytania SDK, a część kart przyjmuje kolory przez I2C.
    fn pause(&self) -> Duration {
        Duration::from_millis(60)
    }
}

/// Wybory zrobione poza programem, według klucza urządzenia.
type Yielded = HashMap<String, (u64, Look)>;

fn lamps(hardware: Hardware, roster: &Roster, yielded: &mut Yielded) -> Vec<Lamp> {
    let mut keys = HashSet::new();
    let paintable = roster.devices.iter().filter(|target| target.paintable);
    paintable
        .map(|target| {
            let key = target.key();
            let first = keys.insert(key.clone());
            let owed = roster.session.holds(&target.device);
            let elsewhere = yielded.remove(&key);
            let output = Controlled {
                session: roster.session.clone(),
                hardware,
                target: target.clone(),
                stream: None,
            };
            Lamp::new(
                key,
                target.part,
                target.instance.clone(),
                target.shape.clone(),
                Box::new(output),
                first,
            )
            .owing(owed)
            .yielding(elsewhere)
        })
        .collect()
}

/// Stan dla strony wspólnego RGB, zanim pojawi się pierwsza klatka.
fn waiting(link: Link) -> Status {
    match link {
        Link::Package => Status::Package,
        Link::Failed | Link::Unreachable => Status::Failed,
        _ => Status::Starting,
    }
}

pub(super) fn run(hardware: Hardware, handle: &Weak<Mutex<Job>>, sessions: &Sessions) {
    migration::run(
        hardware,
        &LooksCache::default().current().keys().cloned().collect(),
    );
    let mut painter = Painter::default();
    let mut painted: Vec<Lamp> = Vec::new();
    let mut yielded = Yielded::new();
    let mut revision = 0;
    while let Some(state) = handle.upgrade() {
        let job = state.lock().unwrap().clone();
        drop(state);
        let roster = sessions.roster(hardware.family);
        let current = roster.as_ref().map_or(0, |roster| roster.revision);
        if revision != current {
            revision = current;
            // Nowa sesja wykryła sprzęt od nowa, więc kolory idą od początku.
            yielded.extend(painted.drain(..).filter_map(Lamp::into_yielded));
            if let Some(roster) = roster {
                painted = lamps(hardware, &roster, &mut yielded);
            }
        }
        let (status, pause) = if revision == 0 {
            (waiting(sessions.link(hardware.family)), IDLE)
        } else {
            let result = painter.paint(&mut painted, &job);
            if result.error.is_some() {
                // Kontroler mógł zmienić indeks albo liczbę diod.
                sessions.survey(hardware.family);
            }
            (result.status(), result.pause)
        };
        super::report(handle, &job, status);
        thread::sleep(pause);
    }
    // OpenRGB użytkownika działa dalej, więc wraca w nim poprzedni efekt.
    if sessions.link(hardware.family) == Link::Attached {
        painted.iter_mut().for_each(Lamp::release);
    }
}
