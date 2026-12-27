//! LumiNGine: lampy i paski w sieci domowej. Hue, Govee, Nanoleaf, WLED
//! i E1.31. Program rozmawia tylko z lampami, które użytkownik dodał.

mod config;
mod e131;
mod govee;
mod grid;
mod hue;
mod live;
mod nanoleaf;
mod net;
mod panel;
mod search;
mod secret;
mod trouble;
mod wled;

use std::io;

use config::{Config, Kind, Light};
use grid::Grid;
use live::{Driver, Live};
use ngine_core::{
    device::Error,
    lights::{Output, Shape},
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, DirectLights, Integration, RgbSupport,
    catalogue::Listed,
    device_panel::{Device, Lights},
    icons::Icon,
};
use trouble::Trouble;

pub const INTEGRATION: Integration = Integration {
    id: "network",
    name: "LumiNGine",
    vendor: "Hue, Govee, Nanoleaf, WLED, E1.31",
    icon: Icon::Lamp,
    accent: 0xffc857,
    description: || t!("network.summary"),
    devices: &[DeviceKind::Strip],
    detect: |_| {
        let lights = added().into_iter().map(|light| DetectedDevice {
            kind: DeviceKind::Strip,
            name: light.name,
            shared_rgb: true,
            instance: Some(light.id),
        });
        lights.collect()
    },
    mount: |tab, _, cx| panel::mount(tab, cx),
    startup: None,
    rgb: Some(RgbSupport::Direct(open_lights)),
    input_profiles: false,
    game_events: false,
    sound: None,
    settings: None,
    batteries: None,
    artwork: &[],
    background: None,
    isolated: || false,
};

/// Rodzaje lamp do listy w `checked.md`. Modeli nie wymieniamy, bo o zgodności
/// decyduje protokół, a nie numer produktu.
pub fn catalogue() -> Vec<Listed> {
    [
        "WLED",
        "E1.31 (sACN)",
        "Govee LAN",
        "Nanoleaf Light Panels, Canvas, Shapes, Elements, Lines",
        "Philips Hue Entertainment",
    ]
    .map(|name| Listed::unchecked(DeviceKind::Strip, name, true))
    .into()
}

/// Nieczytelny plik opisuje strona, a wykrywanie widzi wtedy brak lamp.
fn added() -> Vec<Light> {
    outputs().unwrap_or_default().lights
}

// E1.31 has no discovery for strip lengths. Treat the network configuration
// as its default and keep the universe/channel/priority checks on every open.
fn outputs() -> std::io::Result<Config> {
    use ngine_core::lights::argb::{self, Port};
    let mut config = config::load()?;
    for light in &mut config.lights {
        let n = light.shape().spots().len();
        let port = if let Kind::E131(setup) = &mut light.kind {
            let max = (usize::from(63999 - setup.universe) * 170
                + (513 - usize::from(setup.channel)) / 3)
                .min(e131::MOST_LEDS as usize);
            let port = Port::new("output/stream", "E1.31", n, 1, max);
            let size = argb::lengths(&light.id, std::slice::from_ref(&port))[0];
            setup.leds = size as u32;
            setup.check().map_err(|_| std::io::ErrorKind::InvalidData)?;
            port
        } else {
            let label = match &light.kind {
                Kind::Wled { .. } => "WLED",
                Kind::Govee { .. } => "Govee",
                Kind::Nanoleaf { .. } => "Nanoleaf",
                Kind::Hue { .. } => "Hue",
                Kind::E131(_) => unreachable!(),
            };
            Port::new("output/stream", label, n, n, n)
        };
        argb::register(&light.id, vec![port]);
    }
    Ok(config)
}

fn connected() -> Vec<Device> {
    added()
        .into_iter()
        .map(|light| Device {
            kind: DeviceKind::Strip,
            lights: Some(Lights::from(light.shape())),
            note: note(&light),
            name: light.name,
            instance: light.id,
            connection: None,
        })
        .collect()
}

fn note(light: &Light) -> String {
    let summary = summary(light);
    match trouble::get(&light.id) {
        Some(trouble) => format!("{summary} · {}", trouble.short()),
        None => summary,
    }
}

/// Rodzaj, adres i wielkość w jednym wierszu.
fn summary(light: &Light) -> String {
    match &light.kind {
        Kind::Wled { address, leds, .. } => {
            format!("WLED · {address} · {}", t!("network.leds", leds))
        }
        Kind::E131(setup) => {
            let place = match setup.address {
                Some(address) => address.to_string(),
                None => t!("network.multicast").into(),
            };
            let universe = t!("network.universe_number", setup.universe);
            let leds = t!("network.leds", setup.leds);
            format!("E1.31 · {place} · {universe} · {leds}")
        }
        Kind::Govee {
            address,
            model,
            segments,
        } => {
            let size = match segments {
                1 => t!("network.one_colour").into(),
                _ => t!("network.segments_number", segments),
            };
            format!("Govee {model} · {address} · {size}")
        }
        Kind::Nanoleaf {
            address, layout, ..
        } => {
            let panels = t!("network.panels", layout.len());
            format!("Nanoleaf · {} · {panels}", address.ip())
        }
        Kind::Hue { spots, .. } => {
            format!("Philips Hue · {}", t!("network.lamps", spots.len()))
        }
    }
}

fn failed(error: io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::PermissionDenied => Error::NotPaired,
        io::ErrorKind::InvalidData => Error::UnexpectedReply,
        _ => Error::Unavailable,
    }
}

fn open_lights(instance: &str) -> Option<DirectLights> {
    let config = outputs().ok()?;
    let light = config.light(instance)?;
    if config.conflict(light) {
        return None;
    }
    let (shape, output): (_, Box<dyn Output>) = match &light.kind {
        Kind::Hue { bridge, area, .. } => {
            let opened = open_hue(&config, bridge, area);
            trouble::set(instance, opened.as_ref().err().map(Trouble::of_bridge));
            let (shape, output) = opened.ok()?;
            remember(instance, &shape);
            let n = shape.spots().len();
            ngine_core::lights::argb::register(
                instance,
                vec![ngine_core::lights::argb::Port::new(
                    "output/stream",
                    "Hue",
                    n,
                    n,
                    n,
                )],
            );
            (shape, output)
        }
        _ => (light.shape(), Box::new(open_live(light))),
    };
    Some(DirectLights {
        element: DeviceKind::Strip.art(),
        shape,
        output,
    })
}

fn open_hue(config: &Config, bridge: &str, area: &str) -> io::Result<(Shape, Box<dyn Output>)> {
    // Bez mostka na liście też pomaga tylko ponowne połączenie.
    let bridge = config
        .bridge(bridge)
        .ok_or(io::ErrorKind::PermissionDenied)?;
    hue::open(&search::open(bridge)?, area)
}

/// Strona nie pyta mostka, więc miejsca lamp bierze z ostatniego połączenia.
fn remember(id: &str, shape: &Shape) {
    let fresh: Vec<_> = shape
        .spots()
        .iter()
        .map(|spot| (spot.x.clamp(0., 1.), spot.y.clamp(0., 1.)))
        .collect();
    if fresh.is_empty() {
        return;
    }
    let _ = config::change(|saved| {
        let light = saved.lights.iter_mut().find(|light| light.id == id);
        if let Some(Kind::Hue { spots, .. }) = light.map(|light| &mut light.kind) {
            *spots = fresh;
        }
    });
}

/// Każde połączenie czyta zapis od nowa, bo wyszukiwanie mogło zmienić adres.
fn open_live(light: &Light) -> Live {
    let rhythm = match &light.kind {
        Kind::Govee { segments, .. } => govee::rhythm(*segments),
        Kind::Nanoleaf { .. } => nanoleaf::RHYTHM,
        Kind::Wled { leds, .. } => wled::rhythm(*leds),
        // Hue ma własny strumień i tu nie trafia.
        Kind::E131(_) | Kind::Hue { .. } => e131::RHYTHM,
    };
    let (id, opened) = (light.id.clone(), light.kind.clone());
    let expected = opened.clone();
    let mut revision = config::revision();
    let connect = Box::new(move || {
        let config = outputs().map_err(failed)?;
        let current = config.light(&id).ok_or(Error::Unavailable)?;
        if current.kind != expected || config.conflict(current) {
            return Err(Error::Unavailable);
        }
        let connected = connect(&config, current);
        let error = connected.as_ref().err();
        trouble::set(&id, error.map(|error| Trouble::of_lamp(*error)));
        connected
    });
    let id = light.id.clone();
    let stale = Box::new(move || {
        let now = config::revision();
        if now == revision {
            return false;
        }
        let Ok(config) = outputs() else {
            return true;
        };
        revision = now;
        // Usuniętą lampę trzeba jeszcze oddać przez dotychczasowe połączenie.
        config
            .light(&id)
            .is_some_and(|light| light.kind != opened || config.conflict(light))
    });
    Live::new(rhythm, connect, stale)
}

fn connect(config: &Config, light: &Light) -> Result<Box<dyn Driver>, Error> {
    Ok(match &light.kind {
        Kind::Wled {
            address,
            leds,
            matrix,
        } => Box::new(wled::Wled::connect(
            &light.id,
            *address,
            Grid::new(*leds, *matrix),
        )?),
        Kind::E131(setup) => {
            let sender = config.sender.as_deref().and_then(e131::read_sender);
            let sender = sender.ok_or(Error::Unavailable)?;
            Box::new(e131::Sacn::connect(setup, sender)?)
        }
        Kind::Govee {
            address, segments, ..
        } => Box::new(govee::Govee::connect(&light.id, *address, *segments)?),
        Kind::Nanoleaf {
            address,
            token,
            layout,
            ..
        } => Box::new(nanoleaf::Nanoleaf::connect(
            &light.id, *address, token, layout,
        )?),
        // Hue ma własny strumień.
        Kind::Hue { .. } => return Err(Error::OtherModel),
    })
}

#[cfg(test)]
#[path = "../../../core/runtime/test_support/memory.rs"]
mod memory;
