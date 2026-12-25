mod audio;
mod config;
mod devices;
mod hid;
mod hub;
mod icon;
mod layouts;
mod lighting;
mod models;
mod protocol;
mod tray;
mod ui;
mod widgets;

use devices::{Charge, Model};
use gpui::{App, AppContext, Entity, Global, QuitMode};
use hub::Hub;
use ngine_ui::{Integration, Navigation, icons::Icon};
use protocol::Change;
use tray::Tray;

/// Wszystko, co dzieje się poza oknem: urządzenia, Windows i zasobnik.
#[derive(Clone, Copy, Debug)]
pub enum Event {
    Connected {
        model: &'static Model,
        /// Przez odbiornik radiowy: urządzenie może jeszcze spać.
        wireless: bool,
    },
    Disconnected(&'static Model),
    Change(&'static Model, Change),
    ToggleMute,
    Show,
    Quit,
}

pub const INTEGRATION: Integration = Integration {
    id: "hyperngine",
    name: "HyperNgine",
    vendor: "HyperX",
    description: || ngine_core::t!("hyper.summary"),
    icon: Icon::Mic,
    accent: 0xf45878,
    mount: |_, _, cx| ui::mount(cx.global::<Session>().0.clone(), cx),
    background: Some(start),
    isolated: || false,
};

struct Session(Entity<Hub>);
impl Global for Session {}

fn start(nav: Navigation, cx: &mut App) {
    let (events, inbox) = async_channel::unbounded();
    let mut tray = Tray::new(events.clone())
        .inspect_err(|err| eprintln!("tray: {err}"))
        .ok();
    if tray.is_some() {
        cx.set_quit_mode(QuitMode::Explicit);
    } else {
        nav.show(INTEGRATION.id);
    }
    let hub = cx.new(|_| Hub::new(events));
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
                    if !hub.apply(event) {
                        return;
                    }
                    cx.notify();
                    if let Some(tray) = &mut tray {
                        let battery = hub
                            .devices
                            .iter()
                            .filter(|d| d.ready())
                            .filter_map(|d| Some((d.battery?, d.charge == Charge::Charging)))
                            .min_by_key(|(percent, _)| *percent);
                        tray.update(tray::Shown {
                            connected: hub.connected(),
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
