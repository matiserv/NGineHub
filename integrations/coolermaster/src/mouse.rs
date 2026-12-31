//! Odpytywanie myszy MM710, MM711 i MM712 oraz bateria MM712 i MM731. Pierwsze
//! dwie mają jeden protokół, a pozostałe drugi, taki sam na kablu i przez
//! wspólny odbiornik. Źródła i to, czego na
//! myszach nie sprawdzono: docs/review-coolermaster.md.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance},
    device::{Battery, Connection, Error, Origin, Setting, Settings, Storage},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
};
use ngine_ui::{DeviceKind, device_panel::Device};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Model {
    Mm710,
    Mm711,
    /// MM712 albo MM731. Odbiornik mają wspólny, a model podaje sama mysz.
    Paged {
        radio: bool,
    },
}

const VID: u16 = 0x2516;
pub(super) const MM712: u16 = 0x0169;
pub(super) const MM731: u16 = 0x0167;
pub(super) const RECEIVER: u16 = 0x01b7;

impl Model {
    fn find(pid: u16) -> Option<Self> {
        match pid {
            0x012f => Some(Self::Mm710),
            0x0101 => Some(Self::Mm711),
            MM712 | MM731 => Some(Self::Paged { radio: false }),
            RECEIVER => Some(Self::Paged { radio: true }),
            _ => None,
        }
    }

    fn place(self) -> Place {
        match self {
            Self::Mm710 | Self::Mm711 => Place {
                interface: Some(1),
                usages: &[(0xff00, Some(1))],
            },
            // Odbiornik ma drugi, identycznie opisany interfejs, być może do
            // aktualizacji. Rozróżnia je tylko numer.
            Self::Paged { .. } => Place {
                interface: Some(3),
                usages: &[(0xff0a, Some(1))],
            },
        }
    }

    fn read(self, port: &mut dyn Port) -> Result<Settings, Error> {
        let mut settings = Settings::new(
            match self {
                Self::Mm710 => Storage::Device,
                _ => Storage::UntilReconnected,
            },
            Origin::Device,
        );
        let hertz = match self {
            Self::Paged { radio } => {
                let link = paged::Link { radio };
                let status = link.status(port)?;
                settings.battery_percent = status.battery.map(|battery| battery.percent);
                settings.charging = status.battery.and_then(|battery| battery.charging);
                settings.own_name = Some(status.mouse.name());
                // Układ ustawień MM731 nie jest potwierdzony.
                if status.mouse != paged::Mouse::Mm712 {
                    return Ok(settings);
                }
                settings.physical_profile = Some(status.profile.into());
                paged::rate(&link.block(port)?)?
            }
            _ => wired::rate(port)?,
        };
        Ok(settings.with(Setting::PollingRate, mouse::polling_rate(hertz, 1000)))
    }

    fn write(
        self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<Settings, Error> {
        let now = self.read(port)?;
        let changed = after.changed_from(before);
        if changed.is_empty() {
            return Ok(now);
        }
        if changed != [Setting::PollingRate] {
            return Err(Error::Unavailable);
        }
        let rate = |settings: &Settings| settings.number(Setting::PollingRate);
        if now.own_name != before.own_name
            || !now.same_profile(before)
            || rate(&now) != rate(before)
        {
            return Err(Error::ChangedMeanwhile);
        }
        let hertz = rate(after).ok_or(Error::UnexpectedReply)?;
        match self {
            Self::Paged { radio } => paged::Link { radio }.set_rate(port, hertz)?,
            _ => wired::set_rate(port, hertz, self == Self::Mm710)?,
        }
        self.read(port)
            .map_err(|_| Error::NotConfirmed)?
            .confirm(before, after)
    }
}

const REPLY_TIME: Duration = Duration::from_millis(250);
const WAITS: usize = 4;

/// `size` to długość raportu bez jego numeru, którego te myszy nie używają.
fn exchange(
    port: &mut dyn Port,
    size: usize,
    request: &[u8],
    answers: impl Fn(&[u8]) -> bool,
) -> Result<Vec<u8>, Error> {
    let mut report = vec![0; size + 1];
    report[1..=request.len()].copy_from_slice(request);
    port.send_output(&report)?;
    let mut silent = 0;
    // Mysz sama wysyła też raporty stanu, więc liczymy osobno ciszę i całość.
    for _ in 0..32 {
        match port.input(0, REPLY_TIME)? {
            Some(reply) if answers(&reply) => return Ok(reply),
            Some(_) => {}
            None => {
                silent += 1;
                if silent == WAITS {
                    break;
                }
            }
        }
    }
    Err(Error::Asleep)
}

/// MM710 i MM711.
mod wired {
    use super::*;

    const RATES: [(u32, u8); 4] = [(1000, 1), (500, 2), (250, 4), (125, 8)];
    const READ: [u8; 2] = [0x52, 0xf0];
    const WRITE: [u8; 2] = [0x51, 0xf0];
    /// Po podłączeniu mysz pomija zapisy, dopóki program jej nie przejmie.
    const TAKE_OVER: [u8; 2] = [0x41, 0x80];
    const RELEASE: [u8; 2] = [0x41, 0x00];
    const SAVE: [[u8; 2]; 3] = [[0x41, 0x01], [0x50, 0x55], RELEASE];

    fn ask(port: &mut dyn Port, request: &[u8]) -> Result<Vec<u8>, Error> {
        exchange(port, 64, request, |reply| reply.starts_with(&request[..2]))
    }

    fn code(port: &mut dyn Port) -> Result<u8, Error> {
        let reply = ask(port, &READ)?;
        reply.get(4).copied().ok_or(Error::UnexpectedReply)
    }

    pub fn rate(port: &mut dyn Port) -> Result<u32, Error> {
        mouse::rate_from_code(&RATES, code(port)?).ok_or(Error::UnexpectedReply)
    }

    /// Trwały zapis sprawdzono tylko na MM710. MM711 ma diody i te same
    /// polecenia mogłyby utrwalić w niej klatkę animacji.
    pub fn set_rate(port: &mut dyn Port, hertz: u32, keep: bool) -> Result<(), Error> {
        let wanted = mouse::rate_code(&RATES, hertz).ok_or(Error::UnexpectedReply)?;
        ask(port, &TAKE_OVER)?;
        let written = ask(port, &[WRITE[0], WRITE[1], 0, 0, wanted])
            .and_then(|_| code(port))
            .and_then(|found| (found == wanted).then_some(()).ok_or(Error::NotConfirmed));
        if !keep {
            return written;
        }
        match written {
            Ok(()) => SAVE
                .iter()
                .try_for_each(|command| ask(port, command).map(drop)),
            Err(error) => {
                let _ = ask(port, &RELEASE);
                Err(error)
            }
        }
    }
}

/// MM712 i MM731: blok ustawień w kilku raportach.
mod paged {
    use super::*;

    const RATES: [(u32, u8); 4] = [(125, 1), (250, 2), (500, 3), (1000, 4)];
    const STATUS: u8 = 0x46;
    const PERFORMANCE: u8 = 0x4a;
    const SINGLE: u8 = 0x81;
    const READ: u8 = 0x01;
    const WRITE: u8 = 0x02;
    const BLOCK: usize = 76;
    const STAGE: usize = 1;
    const RATE: usize = 7;
    const PROFILES: u8 = 5;
    const STAGES: u8 = 7;

    pub struct Link {
        pub radio: bool,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Mouse {
        Mm712,
        Mm731,
    }

    impl Mouse {
        pub const fn name(self) -> &'static str {
            match self {
                Self::Mm712 => "Cooler Master MM712",
                Self::Mm731 => "Cooler Master MM731",
            }
        }
    }

    pub struct Status {
        pub mouse: Mouse,
        /// `None`, gdy mysz nie zna poziomu.
        pub battery: Option<Battery>,
        /// Liczony od zera.
        pub profile: u8,
    }

    /// Bloku o innym układzie nie wolno odsyłać z powrotem do myszy.
    pub fn rate(block: &[u8]) -> Result<u32, Error> {
        if block[STAGE] >= STAGES {
            return Err(Error::UnexpectedReply);
        }
        mouse::rate_from_code(&RATES, block[RATE]).ok_or(Error::UnexpectedReply)
    }

    impl Link {
        const fn report(&self) -> usize {
            if self.radio { 32 } else { 64 }
        }

        const fn page(&self) -> usize {
            if self.radio { 19 } else { 61 }
        }

        pub fn status(&self, port: &mut dyn Port) -> Result<Status, Error> {
            let reply = exchange(port, self.report(), &[STATUS, SINGLE, 0], |reply| {
                reply.starts_with(&[STATUS + 1, SINGLE])
            })?;
            let mouse = match reply.get(2) {
                Some(0x50) => Mouse::Mm712,
                Some(0x70) => Mouse::Mm731,
                _ => return Err(Error::OtherModel),
            };
            let &[percent, charging, _, profile] =
                reply.get(10..14).ok_or(Error::UnexpectedReply)?
            else {
                return Err(Error::UnexpectedReply);
            };
            if percent > 100 {
                return Err(Error::UnexpectedReply);
            }
            Ok(Status {
                mouse,
                battery: (percent > 0).then_some(Battery {
                    percent,
                    charging: Some(charging != 0),
                }),
                profile,
            })
        }

        pub fn block(&self, port: &mut dyn Port) -> Result<Vec<u8>, Error> {
            let pages = BLOCK.div_ceil(self.page()) as u8;
            let mut block = Vec::new();
            for page in 0..pages {
                let header = if page == 0 { 0x80 | pages } else { page };
                let request = [PERFORMANCE, SINGLE, READ, page];
                let reply = exchange(port, self.report(), &request, |reply| {
                    reply.starts_with(&[PERFORMANCE + 1, header, READ])
                })?;
                block.extend(
                    reply
                        .get(3..3 + self.page())
                        .ok_or(Error::UnexpectedReply)?,
                );
            }
            block.truncate(BLOCK);
            Ok(block)
        }

        fn store(&self, port: &mut dyn Port, block: &[u8]) -> Result<(), Error> {
            let pages = block.chunks(self.page());
            let count = pages.len() as u8;
            for (page, data) in (0..).zip(pages) {
                let header = if page == 0 { 0x80 | count } else { page };
                let mut request = vec![PERFORMANCE, header, WRITE];
                request.extend(data);
                exchange(port, self.report(), &request, |reply| {
                    reply.starts_with(&[PERFORMANCE + 1, header, WRITE])
                })?;
            }
            Ok(())
        }

        /// Bez polecenia utrwalającego, bo ono zapisuje cały bieżący stan,
        /// także klatkę animacji wysłaną na diody.
        pub fn set_rate(&self, port: &mut dyn Port, hertz: u32) -> Result<(), Error> {
            let code = mouse::rate_code(&RATES, hertz).ok_or(Error::UnexpectedReply)?;
            let status = self.status(port)?;
            if status.mouse != Mouse::Mm712 {
                return Err(Error::OtherModel);
            }
            if status.profile >= PROFILES {
                return Err(Error::UnexpectedReply);
            }
            let before = self.block(port)?;
            rate(&before)?;
            let mut wanted = before.clone();
            wanted[RATE] = code;
            let written = self.store(port, &wanted).and_then(|()| self.block(port));
            // Profil można zmienić przyciskiem w trakcie zapisu, a przez
            // odbiornik może się odezwać inna mysz.
            let same_profile = self
                .status(port)
                .is_ok_and(|now| (now.mouse, now.profile) == (status.mouse, status.profile));
            match written {
                Ok(found) if found == wanted && same_profile => Ok(()),
                _ => {
                    if same_profile {
                        let _ = self.store(port, &before);
                    }
                    Err(Error::NotConfirmed)
                }
            }
        }
    }
}

struct Mouse {
    usb: UsbInstance,
    model: Model,
}

impl Mouse {
    fn talk<T>(&self, action: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        static BUS: Mutex<()> = Mutex::new(());
        let _turn = BUS.lock().unwrap_or_else(PoisonError::into_inner);
        action(&mut self.model.place().open(&self.usb)?)
    }
}

impl Connection for Mouse {
    fn lacks_lighting(&self) -> bool {
        true
    }

    fn read(&self) -> Result<Settings, Error> {
        self.talk(|port| self.model.read(port))
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        let Model::Paged { radio } = self.model else {
            return Ok(None);
        };
        self.talk(|port| Ok(paged::Link { radio }.status(port)?.battery))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|port| self.model.write(port, before, after))
    }
}

pub(super) fn has_settings(pid: u16) -> bool {
    Model::find(pid).is_some()
}

pub(super) fn connected() -> Vec<Device> {
    let scan = HardwareSnapshot::default();
    let devices = scan.usb().iter().filter_map(|usb| {
        if usb.vid != VID || usb.id.is_empty() {
            return None;
        }
        Some(Device {
            kind: DeviceKind::Mouse,
            name: crate::detect::name(usb)?,
            instance: usb.id.clone(),
            connection: Some(Arc::new(Mouse {
                usb: usb.clone(),
                model: Model::find(usb.pid)?,
            })),
            lights: None,
            note: String::new(),
        })
    });
    devices.collect()
}

#[cfg(test)]
mod tests;
