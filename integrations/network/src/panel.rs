//! Dane i operacje dla wspólnego panelu lamp. Sekrety i szczegóły protokołów
//! pozostają poza modelem prezentacji. Skan i parowanie niczego nie zapisują
//! przed przyjęciem odpowiedzi przez aktywne żądanie.
use crate::{
    config::{self, Bridge, ChangeError, Config, Kind, Light, tidy_name},
    e131, govee, hue, nanoleaf, net, search, summary, trouble, wled,
};
use ngine_core::t;
use ngine_ui::network::{
    self as ui, Candidate, Change, Discovery, Failure, Manual, Partner, Target,
};
use std::{io, path::PathBuf};

pub struct Lights;

#[derive(Clone)]
pub enum Addition {
    Lamp(Light),
    Bridge(Bridge),
}

fn describe(config: &Config) -> ui::Config {
    let lights = config
        .lights
        .iter()
        .map(|light| ui::Light {
            id: light.id.clone(),
            name: light.name.clone(),
            details: summary(light),
            leds: match &light.kind {
                Kind::E131(s) => Some(s.leds),
                _ => None,
            },
            segments: match light.kind {
                Kind::Govee { segments, .. } => Some(segments),
                _ => None,
            },
            bridge: match &light.kind {
                Kind::Hue { bridge, .. } => Some(bridge.clone()),
                _ => None,
            },
            panels: match &light.kind {
                Kind::Nanoleaf { address, label, .. } => Some((*address, label.clone())),
                _ => None,
            },
            conflict: config.conflict(light),
        })
        .collect();
    let bridges = config
        .bridges
        .iter()
        .map(|bridge| ui::Bridge {
            id: bridge.id.clone(),
            name: bridge.name.clone(),
            address: search::open(bridge)
                .ok()
                .map(|credentials| credentials.address),
        })
        .collect();
    ui::Config { lights, bridges }
}

fn candidate(light: Light) -> Candidate<Addition> {
    Candidate {
        id: light.id.clone(),
        name: light.name.clone(),
        details: summary(&light),
        data: Addition::Lamp(light),
    }
}

fn failure(error: ChangeError) -> Failure {
    match error {
        ChangeError::Read(reason) => Failure::Read(reason),
        ChangeError::Write(reason) => Failure::Write(reason),
    }
}

fn update(config: &mut Config, command: Change<Addition>) -> Result<(), Failure> {
    match command {
        Change::Add(Addition::Lamp(light)) => {
            if config.conflict(&light) {
                return Err(Failure::Conflict);
            }
            if matches!(light.kind, Kind::E131(_)) && config.sender.is_none() {
                config.sender = Some(e131::new_sender().map_err(|_| Failure::Sender)?);
            }
            config.add(light);
        }
        Change::Add(Addition::Bridge(bridge)) => {
            config.bridges.retain(|known| known.id != bridge.id);
            config.bridges.push(bridge);
        }
        Change::Edit {
            id,
            name,
            segments,
            leds,
        } => {
            let index = config
                .lights
                .iter()
                .position(|l| l.id == id)
                .ok_or(Failure::Changed)?;
            let mut light = config.lights[index].clone();
            if let Some(count) = leds {
                let Kind::E131(setup) = &mut light.kind else {
                    return Err(Failure::Changed);
                };
                setup.leds = count;
                setup.check().map_err(|err| {
                    Failure::Invalid(match err {
                        e131::Wrong::Universe => ui::Wrong::Universe,
                        _ => ui::Wrong::Leds,
                    })
                })?;
                if config.conflict(&light) {
                    return Err(Failure::Conflict);
                }
            }
            if let Some(count) = segments {
                let Kind::Govee { segments, .. } = &mut light.kind else {
                    return Err(Failure::Changed);
                };
                *segments = count;
            }
            light.name = tidy_name(&name, &light.name);
            config.lights[index] = light;
        }
        Change::Remove(id) => config.remove(&id),
        Change::Forget(id) => {
            if config
                .lights
                .iter()
                .any(|light| matches!(&light.kind,Kind::Hue{bridge,..} if *bridge==id))
            {
                return Err(Failure::Changed);
            }
            config.bridges.retain(|known| known.id != id);
        }
    }
    Ok(())
}

impl ui::Provider for Lights {
    type Addition = Addition;
    type Scan = search::Scan;
    const METHODS: &'static [(Manual, &'static str)] = &[
        (Manual::Wled, "WLED"),
        (Manual::Govee, "Govee"),
        (Manual::Nanoleaf, "Nanoleaf"),
        (Manual::E131, "E1.31"),
    ];

    fn load() -> io::Result<ui::Config> {
        config::load().map(|config| describe(&config))
    }

    fn path() -> io::Result<PathBuf> {
        config::path()
    }

    fn change(command: Change<Addition>) -> Result<ui::Config, Failure> {
        let paired = match &command {
            Change::Add(Addition::Lamp(light)) if matches!(light.kind, Kind::Nanoleaf { .. }) => {
                Some(light.id.clone())
            }
            _ => None,
        };
        let mut outcome = Ok(());
        let saved = config::change(|config| outcome = update(config, command)).map_err(failure)?;
        outcome?;
        if let Some(id) = paired {
            trouble::set(&id, None);
        }
        Ok(describe(&saved))
    }

    fn troubles() -> ui::Troubles {
        trouble::all()
            .into_iter()
            .map(|(id, reason)| {
                use trouble::Trouble::*;
                (
                    id,
                    match reason {
                        Silent => ui::Trouble::Silent,
                        Pair => ui::Trouble::Pair,
                        Gone => ui::Trouble::Gone,
                        Busy => ui::Trouble::Busy,
                    },
                )
            })
            .collect()
    }

    fn search(areas_only: bool) -> Result<search::Scan, Failure> {
        search::run(areas_only).map_err(|error| match error {
            search::SearchError::Read(reason) => Failure::Read(reason),
            search::SearchError::Unavailable => Failure::Search,
        })
    }

    fn accept(mut scan: search::Scan) -> Result<Discovery<Addition>, Failure> {
        let mut current = false;
        let saved = config::change(|config| current = scan.apply(config)).map_err(failure)?;
        if !current {
            return Err(Failure::Changed);
        }
        scan.results.publish();
        let results = scan.results;
        let found = results
            .found
            .into_iter()
            .map(|found| match found {
                search::Found::Ready(light) => ui::Found::Ready(candidate(light)),
                search::Found::Panels { address, name } => ui::Found::Panels {
                    address: nanoleaf::host(address),
                    name,
                },
                search::Found::Bridge(bridge) => ui::Found::Bridge(ui::BridgeAddress {
                    id: bridge.id,
                    name: bridge.name,
                    address: bridge.address,
                }),
            })
            .collect();
        let areas = results
            .areas
            .into_iter()
            .map(|area| ui::Area {
                light: candidate(area.light()),
                bridge: area.bridge,
                channels: area.area.channels,
            })
            .collect();
        Ok(Discovery {
            config: describe(&saved),
            results: ui::Results {
                found,
                areas,
                locked: results.locked,
                silent: results.silent,
                govee_blocked: results.govee_blocked,
                incomplete: results.incomplete,
            },
        })
    }

    fn pair(partner: &Partner) -> Result<Option<Addition>, Failure> {
        match partner {
            Partner::Panels(host) => match nanoleaf::pair(*host) {
                Ok(light) => Ok(Some(Addition::Lamp(light))),
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => Ok(None),
                Err(error) if error.kind() == io::ErrorKind::InvalidData => Err(Failure::NoPanels),
                Err(_) => Err(Failure::PairSilent),
            },
            Partner::Bridge(found) => {
                let bridge = hue::Found {
                    id: found.id.clone(),
                    name: found.name.clone(),
                    address: found.address,
                };
                match hue::pair(&bridge) {
                    Ok(credentials) => Ok(Some(Addition::Bridge(Bridge {
                        id: bridge.id,
                        name: tidy_name(&bridge.name, "Hue"),
                        credentials: search::seal(&credentials)
                            .map_err(|_| Failure::Credentials)?,
                    }))),
                    Err(hue::PairError::PressButton) => Ok(None),
                    Err(hue::PairError::Unreachable) => Err(Failure::PairSilent),
                    Err(hue::PairError::Refused) => Err(Failure::Refused),
                }
            }
        }
    }

    fn identify(method: Manual, typed: &str) -> Result<Target<Addition>, Failure> {
        let address = net::resolve(typed).ok_or(Failure::Address)?;
        match method {
            Manual::Wled => wled::identify(address)
                .map(|light| Target::Ready(candidate(light)))
                .map_err(|error| {
                    if error.kind() == io::ErrorKind::InvalidData {
                        Failure::OtherDevice
                    } else {
                        Failure::Silent
                    }
                }),
            Manual::Govee => govee::identify(address)
                .map(|light| Target::Ready(candidate(light)))
                .map_err(|error| {
                    if govee::is_port_taken(&error) {
                        Failure::PortBusy
                    } else {
                        Failure::NoLamp
                    }
                }),
            Manual::Nanoleaf => Ok(Target::Panels(nanoleaf::host(address))),
            Manual::E131 => Ok(Target::Stream(address)),
        }
    }

    fn stream(settings: ui::Stream) -> Result<Candidate<Addition>, Failure> {
        let setup = e131::Setup {
            address: settings.address,
            universe: settings.universe,
            channel: settings.channel,
            leds: settings.leds,
            order: settings.order,
            priority: settings.priority,
        };
        setup.check().map_err(|wrong| {
            Failure::Invalid(match wrong {
                e131::Wrong::Universe => ui::Wrong::Universe,
                e131::Wrong::Channel => ui::Wrong::Channel,
                e131::Wrong::Leds => ui::Wrong::Leds,
                e131::Wrong::Priority => ui::Wrong::Priority,
            })
        })?;
        Ok(candidate(Light {
            id: setup.id(),
            name: format!("E1.31, {}", t!("network.universe_number", setup.universe)),
            kind: Kind::E131(setup),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_ui::network::Provider;

    #[test]
    fn only_new_devices_are_offered() {
        let added = crate::config::tests::wled("wled:a", 30);
        let config = describe(&Config {
            lights: vec![added.clone()],
            ..Default::default()
        });
        assert!(!ui::Found::Ready(candidate(added)).is_new(&config));
        let next = crate::config::tests::wled("wled:b", 30);
        assert!(ui::Found::Ready(candidate(next)).is_new(&config));
        let panels = ui::Found::<Addition>::Panels {
            address: "10.0.0.1:16021".parse().unwrap(),
            name: "Canvas".into(),
        };
        assert!(panels.is_new(&config));
    }

    #[test]
    fn stream_validation_uses_the_device_limit() {
        let settings = ui::Stream {
            address: None,
            universe: 63999,
            channel: 510,
            leds: 2,
            order: e131::Order::Rgb,
            priority: 100,
        };
        assert!(matches!(
            Lights::stream(settings),
            Err(Failure::Invalid(ui::Wrong::Universe))
        ));
    }

    #[test]
    fn resizing_a_stream_rejects_overlap_without_changing_the_previous_footprint() {
        let light = |channel| Light {
            id: format!("e131:{channel}"),
            name: "strip".into(),
            kind: Kind::E131(e131::Setup {
                address: None,
                universe: channel,
                channel: 1,
                leds: 5,
                order: e131::Order::Rgb,
                priority: 100,
            }),
        };
        let mut config = Config {
            lights: vec![light(1), light(2)],
            ..Default::default()
        };
        let resize = |n| Change::Edit {
            id: "e131:1".into(),
            name: "strip".into(),
            segments: None,
            leds: Some(n),
        };
        assert!(update(&mut config, resize(170)).is_ok());
        assert!(matches!(
            update(&mut config, resize(171)),
            Err(Failure::Conflict)
        ));
        assert_eq!(describe(&config).lights[0].leds, Some(170));
    }
    #[test]
    fn editing_after_removal_does_not_add_the_device_back() {
        let mut snapshot = Config::default();
        let command = Change::Edit {
            id: "wled:removed".into(),
            name: "Light".into(),
            segments: None,
            leds: None,
        };
        assert!(matches!(
            update(&mut snapshot, command),
            Err(Failure::Changed)
        ));
        assert!(snapshot.lights.is_empty());
    }
}
