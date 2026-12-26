//! Wbudowane efekty kontrolerów OpenRGB jako ustawienia wspólnego panelu.
use super::{Hardware, Identified, Roster};
use ngine_core::{
    device::{Connection, Error, Setting, Settings},
    openrgb::Effects,
};
use std::sync::Arc;

/// Po odłączeniu nie wolno wysłać efektu do innej sztuki tego samego modelu,
/// nawet jeśli OpenRGB zgłasza ją pod tą samą nazwą.
struct SameInstance {
    hardware: Hardware,
    target: Identified,
    effects: Effects,
}

impl SameInstance {
    fn effects(&self) -> Result<&Effects, Error> {
        if (self.hardware.instance)(&self.target.device) == self.target.instance {
            Ok(&self.effects)
        } else {
            Err(Error::Unavailable)
        }
    }
}

impl Connection for SameInstance {
    fn read(&self) -> Result<Settings, Error> {
        self.effects()?.read()
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.effects()?.write(before, after)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.effects.reshape(changed, draft)
    }
}

pub(super) fn connection(
    hardware: Hardware,
    roster: &Roster,
    target: &Identified,
) -> Option<Arc<dyn Connection>> {
    Some(Arc::new(SameInstance {
        hardware,
        effects: Effects::new(roster.session.clone(), target.device.clone()),
        target: target.clone(),
    }))
}
