//! Kontrolery OpenRGB jednej marki. Wątek działa, dopóki marka ma sprzęt, a gdy
//! nikt nie chce świecić, tylko sprawdza zapis.
use super::{
    Order, Status,
    lamp::{Lamp, Painter},
};
use crate::{
    hardware::{Hardware, Identified, migration},
    openrgb::{Link, Roster, Sessions},
};
use ngine_core::{
    device::Error,
    lights::{Look, LooksCache, Output, watch},
    live::Frame,
    openrgb::{ColorStream, Session},
    pacing::Alarm,
};
use std::{
    collections::{HashMap, HashSet},
    io::ErrorKind,
    sync::{Arc, Weak},
    time::Duration,
};

struct Controlled {
    session: Arc<Session>,
    hardware: Hardware,
    target: Identified,
    stream: Option<ColorStream>,
}

impl Controlled {
    fn allowed(&self) -> bool {
        self.target
            .instance
            .as_deref()
            .is_none_or(|id| crate::hardware::sdk_allowed(id, self.hardware.family))
    }

    /// Po odłączeniu nie wolno podmienić urządzenia na inną sztukę tego samego
    /// modelu, nawet pod tą samą nazwą SDK.
    fn is_same_device(&self) -> bool {
        (self.hardware.instance)(&self.target.device) == self.target.instance
    }
}

impl Output for Controlled {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if !self.allowed() || (self.stream.is_none() && !self.is_same_device()) {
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
        if !self.allowed() {
            self.stream = None;
            return Ok(());
        }
        let result = match self.stream.take() {
            Some(stream) => stream.release(),
            // Zerwany strumień nie zdążył oddać świateł.
            None if !self.session.holds(&self.target.device) => Ok(()),
            None if self.is_same_device() => self.session.release(&self.target.device),
            None => return Err(Error::Unavailable),
        };
        result.map_err(|_| Error::Unavailable)
    }

    fn pause(&self) -> Duration {
        Duration::from_millis(16)
    }

    // Każda klatka to dwa zapytania SDK, a część kart i pamięci przyjmuje kolory
    // przez I2C. Serwer trzyma tylko najnowsze kolory każdego kontrolera, więc
    // wolny sprzęt gubi klatki, zamiast ustawiać je w kolejce.
    fn usual_pause(&self) -> Duration {
        Duration::from_millis(33)
    }

    fn settles(&self) -> Duration {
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
            let mut lamp = Lamp::new(
                key,
                target.part,
                target.instance.clone(),
                target.shape.clone(),
                Box::new(output),
                first,
            )
            .owing(owed)
            .yielding(elsewhere);
            lamp.outputs = target.outputs.clone();
            lamp
        })
        .collect()
}

/// Stan dla strony wspólnego RGB, zanim pojawi się pierwsza klatka.
fn waiting(link: Link) -> Status {
    match link {
        Link::Package => Status::Package,
        Link::Unreachable => Status::Paused,
        Link::Failed => Status::Failed,
        _ => Status::Starting,
    }
}

pub(super) fn run(hardware: Hardware, handle: &Weak<Order>, sessions: &Sessions, alarm: &Alarm) {
    watch::subscribe(alarm);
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
        painter.wake(&job);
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
        let (status, until) = if revision == 0 {
            painter.idle();
            (waiting(sessions.link(hardware.family)), painter.rest())
        } else {
            let result = painter.paint(&mut painted, &job);
            if result.error.is_some() {
                // Kontroler mógł zmienić indeks albo liczbę diod.
                sessions.survey(hardware.family);
            }
            (result.status(), result.until)
        };
        super::report(handle, &job, status);
        alarm.wait(until);
    }
}
