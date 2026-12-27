mod art;
mod audio;
mod config;
mod controls;
mod devices;
mod hid;
mod hub;
mod layouts;
mod lighting;
mod memory;
mod migration;
mod models;
mod panel;
mod protocol;
mod state;
mod tray;
mod wire;

use devices::{Charge, Kind, Model};
use gpui::{App, AppContext, Entity, Global, QuitMode};
use hub::Hub;
use ngine_core::adapters::{UsbInstance, usb_model_id};
use ngine_core::desk::SyncProfile;
use ngine_core::layout::{Layout, LayoutCache};
use ngine_core::lights::{Looks, LooksCache};
use ngine_ui::catalogue::{Listed, Support};
use ngine_ui::{DetectedDevice, DeviceKind, Integration, Navigation, device_panel, icons::Icon};
use protocol::Change;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use tray::Tray;

/// Wszystko, co dzieje się poza oknem: urządzenia, Windows, zasobnik
/// i rozmowy wspólnego panelu ze sprzętem.
pub enum Event {
    Connected {
        target: hid::Target,
        /// Przez odbiornik radiowy: urządzenie może jeszcze spać.
        wireless: bool,
    },
    Disconnected(hid::Target),
    Change(hid::Target, Change),
    Audio(&'static Model, Change),
    Sync(SyncProfile, Arc<Layout>),
    /// Zapisane wyglądy świateł. Panel może działać w innym procesie.
    Looks(Looks),
    ToggleMute,
    /// Pytanie o jedną sztukę. Zamknięty kanał oznacza, że jej nie ma.
    Look(String, Sender<hub::View>),
    Order(hid::Target, hub::Order),
    Show,
    Quit,
}

pub const INTEGRATION: Integration = Integration {
    id: "hyperngine",
    name: "HyperNGine",
    vendor: "HyperX",
    description: || ngine_core::t!("hyper.summary"),
    icon: Icon::Mic,
    accent: ngine_core::badge::Badge::Hyper.accent(),
    devices: &[
        DeviceKind::Keyboard,
        DeviceKind::Mouse,
        DeviceKind::Mousepad,
        DeviceKind::Microphone,
        DeviceKind::Headset,
    ],
    detect: connected,
    mount: |tab, _, cx| {
        device_panel::mount_from(&INTEGRATION, panel::connected, tab, Vec::new(), cx)
    },
    startup: Some(config::STARTUP),
    rgb: Some(ngine_ui::RgbSupport::Embedded),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: None,
    batteries: Some(panel::batteries),
    artwork: art::ALL,
    background: Some(start),
    isolated: || false,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let listed = |model: &Model| {
        // Próbę na tym mikrofonie opisał projekt, z którego pochodzi protokół.
        let support = match model.name {
            "QuadCast 2" => Support::Checked,
            _ => Support::Expected,
        };
        Listed::new(model.kind.into(), format!("HyperX {}", model.name), support)
    };
    models::MODELS.iter().map(listed).collect()
}

impl From<Kind> for DeviceKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Keyboard => Self::Keyboard,
            Kind::Mouse => Self::Mouse,
            Kind::Mousepad => Self::Mousepad,
            Kind::Microphone => Self::Microphone,
            Kind::Headset => Self::Headset,
        }
    }
}

/// Odbiornik może być dostępny, choć urządzenie śpi. Wersję firmware
/// i gotowość sprawdza dopiero panel po otwarciu połączenia HID.
pub fn connected(scan: &ngine_core::adapters::HardwareSnapshot) -> Vec<DetectedDevice> {
    let found = identify(scan.usb().to_vec()).into_iter();
    found
        .map(|(model, instance)| DetectedDevice {
            kind: model.kind.into(),
            name: model.name.to_owned(),
            instance: Some(instance),
            shared_rgb: model.lights.is_some(),
        })
        .collect()
}

/// Model i identyfikator USB każdej sztuki.
fn identify(mut usb: Vec<UsbInstance>) -> Vec<(&'static Model, String)> {
    usb.sort_by(|a, b| a.id.cmp(&b.id));
    let mut devices: Vec<(&'static Model, String)> = Vec::new();
    for model in models::MODELS {
        let ids = model
            .control
            .iter()
            .chain(model.dongle)
            .filter_map(|path| usb_model_id(path.trim_end_matches('#')))
            .collect::<Vec<_>>();
        for item in &usb {
            // Kilka wersji firmware tego samego USB to jeden wpis.
            // Odbiornik i kabel nie muszą należeć do tej samej myszy.
            if ids.contains(&(item.vid, item.pid))
                && !devices.iter().any(|(other, instance)| {
                    *instance == item.id || (model.has_microphone() && other.name == model.name)
                })
            {
                devices.push((model, item.id.clone()));
            }
        }
    }
    devices.sort_by(|a, b| a.0.name.cmp(b.0.name).then(a.1.cmp(&b.1)));
    devices
}

struct Session(Entity<Hub>);
impl Global for Session {}

fn start(nav: Navigation, cx: &mut App) {
    let (events, inbox) = async_channel::unbounded();
    panel::attach(events.clone());
    let mut tray = Tray::new(events.clone())
        .inspect_err(|error| ngine_core::trace::error("hyper tray", error))
        .ok();
    if tray.is_some() {
        cx.set_quit_mode(QuitMode::Explicit);
    } else {
        nav.show(INTEGRATION.id);
    }
    // Profil obserwujemy również w trybie fabrycznym, gdy nie ma jeszcze
    // żadnego wątku LED. Odczyt pliku odbywa się poza wątkiem interfejsu.
    let hub = cx.new(|_| Hub::new(events.clone()));
    let executor = cx.background_executor().clone();
    cx.background_executor()
        .spawn(async move {
            let mut last = SyncProfile::default();
            let mut looks = Looks::new();
            let mut saved = LooksCache::default();
            let mut layout = Arc::new(Layout::default());
            let mut layouts = LayoutCache::default();
            let mut cache = ngine_core::desk::ProfileCache::default();
            while !events.is_closed() {
                if *saved.current() != looks {
                    looks.clone_from(saved.current());
                    if events.send(Event::Looks(looks.clone())).await.is_err() {
                        break;
                    }
                }
                let current = cache.current();
                // Ukrycie pojedynczej myszy w edytorze nie zmienia desk.json.
                // Gdy synchronizacja jest wyłączona, nie sprawdzamy pliku mapy.
                let changed = current.enabled && layouts.current() != layout.as_ref();
                if current != last || changed {
                    if changed {
                        layout = Arc::new(layouts.current().clone());
                    }
                    if events
                        .send(Event::Sync(current, layout.clone()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    last = current;
                }
                executor.timer(std::time::Duration::from_millis(250)).await;
            }
        })
        .detach();
    cx.set_global(Session(hub.clone()));
    cx.on_app_quit(|cx| {
        let hub = cx.global::<Session>().0.clone();
        hub.update(cx, |hub, _| hub.shutdown());
        std::future::ready(())
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(event) = inbox.recv().await {
            match event {
                Event::Quit => {
                    nav.quit();
                    return;
                }
                Event::Show => nav.show(INTEGRATION.id),
                event => hub.update(cx, |hub, cx| {
                    if !hub.apply(event, cx) {
                        return;
                    }
                    cx.notify();
                    if let Some(tray) = &mut tray {
                        let battery = hub
                            .devices
                            .iter()
                            .filter(|d| d.ready())
                            .filter_map(|d| {
                                Some((d.state.battery?, d.state.charge == Charge::Charging))
                            })
                            .min_by_key(|(percent, _)| *percent);
                        tray.update(tray::Shown {
                            connected: !hub.devices.is_empty(),
                            muted: hub.microphone().map(|device| device.muted()),
                            battery,
                        });
                    }
                }),
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(vid: u16, pid: u16, id: &str) -> UsbInstance {
        UsbInstance {
            vid,
            pid,
            id: id.into(),
        }
    }

    #[test]
    fn inventory_keeps_identical_mice_but_merges_firmware_revisions() {
        let found = identify(vec![
            usb(0x03f0, 0x0d97, "b"),
            usb(0x03f0, 0x0d97, "a"),
            usb(0x03f0, 0x0d97, "a"),
            usb(0x03f0, 0x0f98, "receiver"),
            usb(0x03f0, 0x07af, "mic"),
            usb(0x1234, 0x07af, "other"),
        ]);
        assert_eq!(found.len(), 4);
        assert_eq!(
            found
                .iter()
                .filter(|(model, _)| model.kind == Kind::Mouse)
                .map(|(_, instance)| instance.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "receiver"]
        );
        assert!(
            found.iter().any(|(model, _)| model.kind == Kind::Mouse
                && model.name == "Pulsefire Haste 2 Wireless")
        );
        assert!(
            found
                .iter()
                .any(|(model, _)| model.kind == Kind::Microphone && model.name == "QuadCast 2")
        );
        assert!(
            identify(vec![
                usb(0x1234, 0x07af, "other"),
                usb(0x03f0, 0x09af, "led")
            ])
            .is_empty()
        );
    }

    #[test]
    fn every_catalog_entry_can_be_found_without_opening_hid() {
        for model in models::MODELS {
            let kind = DeviceKind::from(model.kind);
            assert!(INTEGRATION.devices.contains(&kind));
            for path in model.control.iter().chain(model.dongle) {
                let id = ngine_core::adapters::usb_model_id(path.trim_end_matches('#')).unwrap();
                assert!(
                    identify(vec![usb(id.0, id.1, "test")])
                        .iter()
                        .any(|(found, _)| found.name == model.name && found.kind == model.kind),
                    "{path}"
                );
            }
        }
    }
}

pub fn chatmix_sources() -> Vec<(String, String)> {
    connected(&Default::default())
        .into_iter()
        .filter(|device| device.name == "Cloud Alpha 2 Wireless")
        .filter_map(|device| Some((device.instance?, device.name)))
        .collect()
}
pub use panel::chatmix;
