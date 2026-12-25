//! Wbudowane efekty kontrolerów OpenRGB we wspólnym panelu ustawień.
use super::{Hardware, Identified, Panel};
use crate::{
    DeviceKind,
    device_panel::{self, Device},
};
use gpui::{AnyView, App, Context};
use ngine_core::{
    device::{Connection, Error, Setting, Settings},
    openrgb::{Effects, Session},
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

fn view(
    hardware: Hardware,
    session: Arc<Session>,
    target: &Identified,
    name: String,
    cx: &mut App,
) -> Option<AnyView> {
    let part = (hardware.position)(&target.device);
    let kind = DeviceKind::ALL.into_iter().find(|kind| kind.art() == part);
    let device = Device {
        // Wentylatory i obudowy nie mają kategorii w menu, a listę kontrolerów
        // zawęził już ten panel.
        kind: kind.unwrap_or(DeviceKind::Motherboard),
        name,
        instance: target
            .instance
            .clone()
            .unwrap_or_else(|| target.device.location.clone()),
        connection: Some(Arc::new(SameInstance {
            hardware,
            effects: Effects::new(session, target.device.clone()),
            target: target.clone(),
        })),
    };
    device_panel::embed(vec![device], None, cx)
}

impl Panel {
    /// Kontroler oddany wspólnemu RGB traci panel efektów, a po zwolnieniu
    /// dostaje nowy, który odczyta aktualny stan.
    pub(super) fn update_effects(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.snapshot.session.clone() else {
            self.snapshot.effects.clear();
            return;
        };
        let count = self.snapshot.devices.len();
        self.snapshot.effects.resize_with(count, || None);
        for index in 0..count {
            let target = self.snapshot.devices[index].clone();
            if !target.has_effects || self.shared(&target, cx) {
                self.snapshot.effects[index] = None;
            } else if self.snapshot.effects[index].is_none() {
                let name = self.effects_title(&target, cx);
                let view = view(self.hardware, session.clone(), &target, name, cx);
                self.snapshot.effects[index] = view;
            }
        }
    }

    /// Dwie takie same karty rozróżnia dopiero adres magistrali.
    fn effects_title(&self, target: &Identified, cx: &App) -> String {
        let device = &target.device;
        let name = self.display_name(target.instance.as_deref(), &device.name, cx);
        let devices = self.snapshot.devices.iter();
        let twins = devices.filter(|other| other.device.name == device.name);
        if target.instance.is_none() && twins.count() > 1 {
            format!("{name} · {}", device.location)
        } else {
            name
        }
    }
}
