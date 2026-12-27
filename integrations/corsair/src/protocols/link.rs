//! iCUE LINK. Koncentrator zwraca jedną listę modułów i przyjmuje jedną
//! klatkę RGB dla obu portów. Ekran pompy to osobne urządzenie USB.
//! Źródła protokołu i ograniczenia: docs/corsair-link.md.

mod layout;
mod lcd;
mod panel;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{LazyLock, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use ngine_core::{
    adapters::UsbInstance,
    device::{Error, exclusive},
    layout::Element,
    lights::{Output, Shape, argb},
    live::Frame,
    t, trace,
};
use ngine_ui::DirectLights;

use super::{Debt, node::guard, open, port::Port};
use crate::{catalog::CORSAIR, icue};
use layout::{Firmware, Layout, Problem};
pub use lcd::{register_screen, screens_start, screens_stop};
pub use panel::editors;

pub const HUB: u16 = 0x0c3f;
pub const LCD: u16 = 0x0c4e;
pub const XD5_LCD: u16 = 0x0c43;

pub fn is_lcd(pid: u16) -> bool {
    matches!(pid, LCD | XD5_LCD)
}

// Rozmiary bez zerowego numeru raportu HID.
const SIZE: usize = 512;
const PART: usize = SIZE - 4;
const TIMEOUT: Duration = Duration::from_millis(500);
const REFRESH: Duration = Duration::from_secs(8);

fn rival() -> bool {
    icue::is_running() || ngine_core::openrgb::external_active()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

// Sam skan USB nie przełącza trybu kontrolera. Odczyt w panelu jest jawny.
type Scan = Result<Layout, Problem>;
static SCANS: LazyLock<Mutex<BTreeMap<String, Scan>>> = LazyLock::new(Mutex::default);
static BUSY: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

struct Lease(String);

impl Lease {
    fn claim(instance: &str) -> Result<Self, Error> {
        lock(&BUSY)
            .insert(instance.to_owned())
            .then(|| Self(instance.to_owned()))
            .ok_or(Error::Unavailable)
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        lock(&BUSY).remove(&self.0);
    }
}

fn cached(usb: &UsbInstance) -> Option<Scan> {
    lock(&SCANS).get(&usb.id).cloned()
}

pub fn ports(usb: &UsbInstance) -> Vec<argb::Port> {
    if usb.vid == CORSAIR
        && usb.pid == HUB
        && let Some(Ok(layout)) = cached(usb)
    {
        layout.ports()
    } else {
        Vec::new()
    }
}

pub fn shape(usb: &UsbInstance) -> Shape {
    if is_lcd(usb.pid) {
        return lcd::shape();
    }
    let count = cached(usb)
        .and_then(Result::ok)
        .map_or(1, |layout| layout.len());
    Shape::line(Element::Strip, count)
}

pub fn note(usb: &UsbInstance) -> String {
    if is_lcd(usb.pid) {
        t!("corsair.link.lcd").into()
    } else if let Some(Err(error)) = cached(usb) {
        error.message()
    } else {
        t!("corsair.link.hub").into()
    }
}

pub fn open_lights(usb: &UsbInstance) -> Result<DirectLights, Error> {
    if usb.vid != CORSAIR || (!is_lcd(usb.pid) && usb.pid != HUB) || usb.id.is_empty() {
        return Err(Error::OtherModel);
    }
    if rival() {
        return Err(Error::Unavailable);
    }
    let lease = Lease::claim(&usb.id)?;
    let output: Box<dyn Output> = if is_lcd(usb.pid) {
        Box::new(lcd::open(usb, lease)?)
    } else {
        Box::new(connect(usb, lease)?)
    };
    Ok(DirectLights {
        element: Element::Strip,
        shape: shape(usb),
        output,
    })
}

fn probe(usb: &UsbInstance) -> Scan {
    if usb.vid != CORSAIR || usb.pid != HUB {
        return Err(Problem::Io(Error::OtherModel));
    }
    let Ok(lease) = Lease::claim(&usb.id) else {
        return cached(usb).unwrap_or(Err(Problem::Io(Error::Unavailable)));
    };
    let _turn = exclusive(&usb.id)?;
    let mut hub = connect(usb, lease)?;
    hub.release()?;
    Ok(hub.layout.clone())
}

fn connect(usb: &UsbInstance, lease: Lease) -> Result<Hub<super::HidPort>, Problem> {
    if rival() {
        return Err(Error::Unavailable.into());
    }
    let port = open(usb, (0xff42, Some(1)), None)?;
    let result = Hub::start(port, lease, rival);
    let scan = result
        .as_ref()
        .map(|hub| hub.layout.clone())
        .map_err(|e| *e);
    if let Err(problem) = scan {
        trace::note("corsair", format_args!("LINK: {}", problem.message()));
    } else if let Ok(layout) = &scan {
        argb::register(&usb.id, layout.ports());
    }
    lock(&SCANS).insert(usb.id.clone(), scan);
    result
}

// Lista zamknięta. Żadne polecenie nie dotyczy obrotów, krzywych, pomiarów,
// ustawień pamięci urządzenia ani przeprogramowania liczby diod adaptera.
#[derive(Clone, Copy)]
enum Command<'a> {
    Firmware,
    Software,
    Hardware,
    CloseList,
    OpenList,
    Read,
    CloseRgb,
    OpenRgb,
    First(&'a [u8]),
    More(&'a [u8]),
}

impl Command<'_> {
    fn report(self) -> [u8; SIZE] {
        let mut data = [0; SIZE];
        data[1] = 1;
        let command: &[u8] = match self {
            Self::Firmware => &[2, 0x13],
            Self::Software => &[1, 3, 0, 2],
            Self::Hardware => &[1, 3, 0, 1],
            Self::CloseList => &[5, 1, 1, 0x36],
            Self::OpenList => &[0x0d, 1, 0x36],
            Self::Read => &[8, 1],
            Self::CloseRgb => &[5, 1, 1, 0x22],
            Self::OpenRgb => &[0x0d, 0, 0x22],
            Self::First(_) => &[6, 0],
            Self::More(_) => &[7, 0],
        };
        data[2..2 + command.len()].copy_from_slice(command);
        if let Self::First(chunk) | Self::More(chunk) = self {
            data[4..4 + chunk.len()].copy_from_slice(chunk);
        }
        data
    }
}

struct Hub<P: Port> {
    port: P,
    _lease: Lease,
    rival: fn() -> bool,
    debt: Debt,
    layout: Layout,
    sent: Option<Instant>,
}

impl<P: Port> Hub<P> {
    fn start(port: P, lease: Lease, rival: fn() -> bool) -> Result<Self, Problem> {
        if port.room() != SIZE {
            return Err(Error::OtherModel.into());
        }
        let mut hub = Self {
            port,
            debt: Debt(lease.0.clone()),
            _lease: lease,
            rival,
            layout: Layout::default(),
            sent: None,
        };
        let _lock = guard()?;
        let firmware = Firmware::parse(&hub.ask(Command::Firmware)?)?;
        // Timeout po przejęciu nie znaczy, że hub nie zmienił trybu.
        // Drop przywraca profil także przy błędzie odczytu listy.
        hub.debt.owe();
        hub.ask(Command::Software)?;
        hub.layout = hub.discover(firmware)?;
        Ok(hub)
    }

    fn ask(&mut self, command: Command<'_>) -> Result<Vec<u8>, Error> {
        if (self.rival)() {
            self.debt.settle();
            return Err(Error::Unavailable);
        }
        self.port.send(0, &command.report())?;
        let answer = self.port.receive(TIMEOUT)?.ok_or(Error::Unavailable)?;
        if answer.len() != SIZE {
            return Err(Error::UnexpectedReply);
        }
        // Zamknięcie nieaktywnego uchwytu przed otwarciem może zwrócić
        // błąd. O przyjęciu operacji decydują otwarcie i każde żądanie.
        if answer[3] != 0 && !matches!(command, Command::CloseList | Command::CloseRgb) {
            return Err(Error::NotConfirmed);
        }
        Ok(answer)
    }

    fn discover(&mut self, firmware: Firmware) -> Scan {
        self.ask(Command::CloseList)?;
        self.ask(Command::OpenList)?;
        let mut data = self.ask(Command::Read)?;
        let layout = match Layout::parse(firmware, &data) {
            Err(Problem::Truncated) => {
                let tail = self.ask(Command::Read)?;
                data.extend_from_slice(&tail[4..]);
                Layout::parse(firmware, &data)
            }
            other => other,
        };
        self.ask(Command::CloseList)?;
        layout
    }

    fn paint(&mut self, frame: &Frame) -> Result<(), Error> {
        let data = self.layout.frame(frame)?;
        let _lock = guard()?;
        self.ask(Command::CloseRgb)?;
        self.ask(Command::OpenRgb)?;
        for (index, chunk) in data.chunks(PART).enumerate() {
            self.ask(if index == 0 {
                Command::First(chunk)
            } else {
                Command::More(chunk)
            })?;
        }
        self.ask(Command::CloseRgb)?;
        self.sent = Some(Instant::now());
        Ok(())
    }
}

impl<P: Port> Output for Hub<P> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if !self.debt.is_owed() {
            return Err(Error::Unavailable);
        }
        let result = self.paint(frame);
        if result.is_err() {
            let _ = self.release();
        }
        result
    }

    fn release(&mut self) -> Result<(), Error> {
        if self.debt.is_owed() {
            if !(self.rival)() {
                let _lock = guard()?;
                self.ask(Command::Hardware)?;
            }
            self.debt.settle();
        }
        self.sent = None;
        Ok(())
    }

    fn refresh_at(&self) -> Option<Instant> {
        self.sent.map(|at| at + REFRESH)
    }
}

impl<P: Port> Drop for Hub<P> {
    fn drop(&mut self) {
        if self.release().is_err() {
            trace::note(
                "corsair",
                format_args!("LINK: {}", Error::NotConfirmed.message()),
            );
        }
    }
}
