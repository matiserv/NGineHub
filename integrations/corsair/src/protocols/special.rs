//! Pozostałe protokoły USB Corsair. Oddzielny transport dla SABRE V2,
//! nowszych urządzeń z trzybajtowym nagłówkiem oraz dwóch starszych modeli.
mod live;
mod modern;
mod sabre2;
#[cfg(test)]
mod tests;

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use ngine_core::{
    adapters::UsbInstance,
    device::{Error, Identity, Input, Origin, Setting, Settings, Storage, Unit, Value},
    lights::{Output, Shape, Spot},
    protocols::mouse,
    t,
};

use super::{
    After, Family,
    port::{HidPort, Port, Usage},
    turn,
};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Kind {
    Hs80,
    DarkCore,
    Clipper,
    Sabre2,
    Sabre2Receiver,
    Sabre3,
    Nightsword,
    Receiver,
}

impl Kind {
    pub fn shape(self, pid: u16) -> Option<Shape> {
        let single = || Shape::zones([Spot::new(0.5, 0.5)]);
        Some(match self {
            Self::Clipper => Shape::Keys { full: false },
            Self::Hs80 | Self::Sabre3 => single(),
            Self::Receiver if pid == 0x2b42 => single(),
            Self::Nightsword | Self::Receiver => Shape::zones([
                Spot::new(0.5, 0.65),
                Spot::new(0.5, 0.28),
                Spot::new(0.5, 0.92),
            ]),
            Self::DarkCore => Shape::zones([
                Spot::new(0.5, 0.65),
                Spot::new(0.5, 0.28),
                Spot::new(0.12, 0.58),
            ]),
            Self::Sabre2 | Self::Sabre2Receiver => return None,
        })
    }

    pub fn settings(self, usb: &UsbInstance) -> Panel {
        Panel {
            kind: self,
            pid: usb.pid,
            id: usb.id.clone(),
        }
    }

    fn port(self, usb: &UsbInstance) -> Result<HidPort, Error> {
        match self {
            Self::Hs80 => HidPort::vendor(usb, 3, 15),
            Self::Clipper => HidPort::vendor(usb, 2, 64),
            Self::Nightsword => HidPort::vendor(usb, 1, 512),
            Self::DarkCore => {
                let port = super::open(usb, super::nxp::PLACE, None)?;
                let name = port.product()?.to_ascii_uppercase();
                if port.room() != 64 || !name.contains("DARK CORE RGB SE") {
                    return Err(Error::OtherModel);
                }
                Ok(port)
            }
            _ => HidPort::vendor(usb, 1, 64),
        }
    }

    pub fn output(self, usb: &UsbInstance) -> Result<Box<dyn Output>, Error> {
        let _turn = turn(&usb.id);
        let mut port = self.port(usb)?;
        let peer = self.probe(&mut port, usb.pid)?;
        Ok(Box::new(live::Live::new(
            port,
            peer,
            usb.pid,
            &usb.id,
            super::rival,
        )))
    }

    fn probe(self, port: &mut dyn Port, pid: u16) -> Result<Peer, Error> {
        let mut peer = Peer {
            kind: self,
            pid,
            path: 0,
            serial: Vec::new(),
        };
        match self {
            Self::Hs80 if port.room() != 15 => return Err(Error::OtherModel),
            Self::Hs80 => {}
            Self::DarkCore => {
                let firmware = feature(port, 1)?;
                if firmware[8..10] == [0, 0] {
                    return Err(Error::OtherModel);
                }
            }
            Self::Sabre2 | Self::Sabre2Receiver => sabre2::identify(port, &mut peer)?,
            Self::Receiver => peer = modern::paired(port, pid)?,
            _ => modern::firmware(port, 0)?,
        }
        Ok(peer)
    }
}

/// Numer węzła i identyfikator z listy parowania obowiązują tylko dla
/// bieżącej trasy. Nie wypisujemy numeru seryjnego w panelu ani w logach.
#[derive(Clone, PartialEq, Eq)]
struct Peer {
    kind: Kind,
    pid: u16,
    path: u8,
    serial: Vec<u8>,
}

impl Peer {
    fn identity(&self) -> Identity {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut code = DefaultHasher::new();
        self.serial.hash(&mut code);
        Identity::Own(format!(
            "{:04x}-{}-{:016x}",
            self.pid,
            self.path,
            code.finish()
        ))
    }

    fn battery(&self, port: &mut dyn Port) -> Result<Option<u8>, Error> {
        let percent = match self.kind {
            Kind::Clipper | Kind::Hs80 => return Ok(None),
            Kind::DarkCore => {
                let response = feature(port, 0x50)?;
                match response[4] {
                    level @ 0..=4 => level * 25,
                    _ => return Err(Error::UnexpectedReply),
                }
            }
            Kind::Sabre2 | Kind::Sabre2Receiver => sabre2::battery(port)?,
            _ => modern::battery(port, self.path)?,
        };
        Ok(Some(percent))
    }
}

fn feature(port: &mut dyn Port, index: u8) -> Result<Vec<u8>, Error> {
    let mut request = [0; 64];
    request[..2].copy_from_slice(&[0x0e, index]);
    port.send_feature(0, &request)?;
    let data = port.feature(0)?;
    if data.len() < 64 || !data.starts_with(&request[..2]) {
        return Err(Error::OtherModel);
    }
    Ok(data)
}

/// Odrzuca stare raporty przed zapytaniem. Liczba prób jest ograniczona
/// także przy stale napływających zdarzeniach.
fn exchange(port: &mut dyn Port, data: &[u8]) -> Result<Vec<u8>, Error> {
    if data.len() > port.room() {
        return Err(Error::OtherModel);
    }
    for _ in 0..8 {
        if port.receive(Duration::ZERO)?.is_none() {
            port.send(0, data)?;
            let deadline = std::time::Instant::now() + Duration::from_millis(350);
            for _ in 0..64 {
                let wait = deadline
                    .checked_duration_since(std::time::Instant::now())
                    .ok_or(Error::Asleep)?;
                let response = port.receive(wait)?.ok_or(Error::Asleep)?;
                let matches = match data {
                    [8, op, ..] if data.len() == 17 => response.len() >= 17 && response[1] == *op,
                    [target, 1, channel, op, ..] => {
                        (response.len() >= 5 && response.starts_with(&[*target, 0, *channel, *op]))
                            || (*channel == 2
                                && response.len() >= 3
                                && response.starts_with(&[*target, *op]))
                    }
                    _ => false,
                };
                if matches {
                    return Ok(response);
                }
            }
            return Err(Error::UnexpectedReply);
        }
    }
    Err(Error::UnexpectedReply)
}

pub struct Panel {
    kind: Kind,
    pid: u16,
    id: String,
}

// Tylko ustawienia, dla których nie ma wiarygodnego odczytu. Zmiany
// pamiętamy do końca procesu. Obcego urządzenia na tym samym porcie nie
// wolno utożsamiać z poprzednią myszą.
type Remembered = HashMap<String, (Identity, Vec<(Setting, Value)>)>;
static LAST: LazyLock<Mutex<Remembered>> = LazyLock::new(Mutex::default);

impl Panel {
    fn controls(&self, peer: &Peer) -> Settings {
        let mut sheet = Settings::new(Storage::UntilReconnected, Origin::Assumed);
        sheet.identity = peer.identity();
        if self.kind == Kind::Receiver || self.kind == Kind::Sabre2Receiver {
            sheet.own_name =
                crate::catalog::Model::find(crate::catalog::CORSAIR, peer.pid).map(|m| m.name);
        }
        let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let known = last.get(&self.id).filter(|(id, _)| id == &sheet.identity);
        let add = |setting, input| {
            let value = known.and_then(|(_, values)| values.iter().find(|(s, _)| *s == setting));
            (setting, input, value.map(|(_, v)| *v))
        };
        let mut fields = Vec::new();
        match peer.kind {
            Kind::Clipper => fields.push(add(
                Setting::Brightness,
                Input::range(100, 0..=100, 1, Unit::Percent),
            )),
            Kind::Sabre2 | Kind::Sabre2Receiver => {
                for n in 1..=5 {
                    fields.push(add(
                        Setting::DpiStage(n),
                        mouse::dpi(400 * u32::from(n), 100..=33000, 50),
                    ));
                }
                fields.push(add(
                    Setting::ActiveDpiStage,
                    Input::range(1, 1..=5, 1, Unit::Level),
                ));
                sheet.notice = Some(t!("corsair_nodes.sabre"));
            }
            Kind::Nightsword | Kind::Sabre3 => {
                let high = if peer.kind == Kind::Nightsword {
                    26000
                } else {
                    42000
                };
                fields.push(add(Setting::DpiStage(1), mouse::dpi(800, 100..=high, 50)));
                sheet.notice = Some(t!("corsair.notice.mouse_lights"));
            }
            Kind::DarkCore => {
                fields.push(add(Setting::AngleSnapping, Input::Toggle(false)));
                sheet.notice = Some(t!("corsair.lights.mouse"));
            }
            _ => {}
        }
        if matches!(
            peer.kind,
            Kind::Sabre2 | Kind::Sabre2Receiver | Kind::Nightsword | Kind::Sabre3
        ) {
            for setting in [
                Setting::AngleSnapping,
                Setting::MotionSync,
                Setting::RippleControl,
            ] {
                fields.push(add(setting, Input::Toggle(false)));
            }
        }
        let mut all_known = !fields.is_empty();
        for (setting, input, saved) in fields {
            sheet = sheet.with(setting, input);
            sheet.not_reported.push(setting);
            all_known &= saved.is_some_and(|v| sheet.set(setting, v));
        }
        if all_known {
            sheet.origin = Origin::Remembered;
        }
        sheet
    }

    fn remember(&self, identity: Identity, setting: Setting, value: Value) {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let entry = last
            .entry(self.id.clone())
            .or_insert_with(|| (identity.clone(), Vec::new()));
        if entry.0 != identity {
            *entry = (identity, Vec::new());
        }
        entry.1.retain(|(s, _)| *s != setting);
        entry.1.push((setting, value));
    }
}

impl Family for Panel {
    const PLACE: Usage = (0xff42, Some(1));

    fn open(&self, usb: &UsbInstance) -> Result<HidPort, Error> {
        self.kind.port(usb)
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let peer = self.kind.probe(port, self.pid)?;
        let mut sheet = self.controls(&peer);
        sheet.battery_percent = peer.battery(port)?;
        Ok(sheet)
    }

    fn write(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<After, Error> {
        let peer = self.kind.probe(port, self.pid)?;
        if before.identity != peer.identity() || before.identity != after.identity {
            return Err(Error::ChangedMeanwhile);
        }
        peer.battery(port)?;
        let mut checked = self.controls(&peer);
        let mut changes = after.changed_from(before);
        changes.sort_by_key(|s| *s == Setting::ActiveDpiStage);
        for &setting in &changes {
            let value = after.value(setting).ok_or(Error::NotConfirmed)?;
            if !checked.set(setting, value) || checked.value(setting) != Some(value) {
                return Err(Error::NotConfirmed);
            }
        }
        for setting in changes {
            let value = checked.value(setting).ok_or(Error::NotConfirmed)?;
            match peer.kind {
                Kind::Sabre2 | Kind::Sabre2Receiver => sabre2::write(port, setting, value)?,
                Kind::DarkCore => {
                    let (Setting::AngleSnapping, Value::Toggle(on)) = (setting, value) else {
                        return Err(Error::NotConfirmed);
                    };
                    // Ustawienie bieżące, bez zapisu profilu sprzętowego.
                    port.send(0, &[7, 0x13, 4, 0, u8::from(on)])?;
                }
                Kind::Clipper | Kind::Sabre3 | Kind::Nightsword => {
                    modern::write(port, &peer, setting, value)?
                }
                _ => return Err(Error::OtherModel),
            }
            self.remember(peer.identity(), setting, value);
        }
        Ok(After::Ready)
    }
}
