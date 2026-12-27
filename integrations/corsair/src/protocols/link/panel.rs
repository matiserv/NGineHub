//! Możliwości LINK. Podgląd wykorzystuje tę samą klatkę co sprzęt,
//! bez otwierania interfejsu USB ani wysyłania danych.
use super::{
    HUB, XD5_LCD, cached, is_lcd,
    lcd::{self, Content, Settings},
    probe, rival,
};
use crate::catalog::CORSAIR;
use ngine_core::{adapters::HardwareSnapshot, t};
use ngine_ui::extras::peripherals::{self as ui, Controller, Feature, Modules, Peripheral, Screen};
use std::io;

pub fn peripherals() -> Vec<Peripheral> {
    HardwareSnapshot::default()
        .usb()
        .iter()
        .filter(|usb| usb.vid == CORSAIR && (usb.pid == HUB || is_lcd(usb.pid)))
        .map(|usb| {
            let (name, feature) = if is_lcd(usb.pid) {
                let name = if usb.pid == XD5_LCD {
                    "iCUE LINK XD5 LCD"
                } else {
                    "iCUE LINK LCD"
                };
                (
                    name,
                    Feature::Screen(Screen {
                        load,
                        save,
                        import: Settings::import,
                        note: t!("corsair.link.lcd"),
                        image_hint: t!("corsair.link.image_hint"),
                        round: true,
                    }),
                )
            } else {
                (
                    "iCUE LINK System Hub",
                    Feature::Controller(Controller {
                        note: t!("corsair.link.probe_hint"),
                        cached: |usb| {
                            cached(usb).map(|result| {
                                result
                                    .map(|layout| Modules {
                                        summary: layout.summary(),
                                        modules: layout
                                            .modules
                                            .iter()
                                            .map(|m| (m.label(), m.visible))
                                            .collect(),
                                        note: layout.hidden().then(|| t!("corsair.link.hidden")),
                                    })
                                    .map_err(|error| error.message())
                            })
                        },
                        probe: |usb| {
                            if rival() {
                                return Err(t!("corsair.link.conflict").into());
                            }
                            probe(usb).map(drop).map_err(|error| error.message())
                        },
                    }),
                )
            };
            Peripheral {
                usb: usb.clone(),
                name,
                feature,
            }
        })
        .collect()
}

fn load(id: &str, previous: Option<usize>) -> (ui::Settings, Option<image::RgbImage>) {
    let settings = Settings::get(id);
    let frame =
        (previous != Some(settings.revision)).then(|| lcd::RING.preview(settings.background()));
    let content = match settings.content {
        Content::Rgb => ui::Content::Rgb,
        Content::Clock => ui::Content::Clock,
        Content::Photo => ui::Content::Photo,
    };
    (
        ui::Settings {
            content,
            brightness: settings.brightness,
            rotation: settings.rotation,
            photo: settings.photo,
            revision: settings.revision,
        },
        frame,
    )
}

fn save(id: &str, settings: ui::Settings) -> io::Result<()> {
    let content = match settings.content {
        ui::Content::Rgb => Content::Rgb,
        ui::Content::Clock => Content::Clock,
        ui::Content::Photo => Content::Photo,
    };
    Settings {
        content,
        brightness: settings.brightness,
        rotation: settings.rotation,
        photo: settings.photo,
        revision: settings.revision,
    }
    .save(id)
}
