//! Adapter silnika do wspólnego panelu sterowania. Zmiany dotyczą tylko
//! pól edytowanych przez użytkownika i sesji wskazanej przy odczycie.
use crate::{detect, link};
use lifengine_core::{self as engine, Command, Update, config, gadget, onboard};
use ngine_ui::{
    driving as ui,
    link::{Link, Message},
};
use std::collections::BTreeMap;

pub struct Driver {
    link: Link<Command>,
    // Pozostałe pola urządzenia nie są częścią edytora przypisań.
    current: BTreeMap<String, gadget::GadgetSettings>,
}

impl ui::Provider for Driver {
    type Reply = Update;
    fn open() -> (Self, async_channel::Receiver<Message<Update>>) {
        let (link, inbox) = Link::start(engine::ipc::connect_full, link::start_engine);
        (
            Self {
                link,
                current: BTreeMap::new(),
            },
            inbox,
        )
    }
    fn source() -> ui::Source {
        ui::Source {
            notice,
            plugin_notice: |games| ngine_core::t!("life.games.plugin_hint", games),
            games: &[
                ("Assetto Corsa", "acs.exe"),
                ("Assetto Corsa EVO", "assettocorsaevo.exe"),
                ("Euro Truck Simulator 2", "eurotrucks2.exe"),
            ],
            max_profile_name: 23,
            led_groups: &[
                || ngine_core::t!("life.leds.outer"),
                || ngine_core::t!("life.leds.second"),
                || ngine_core::t!("life.leds.third"),
                || ngine_core::t!("life.leds.fourth"),
                || ngine_core::t!("life.leds.inner"),
            ],
            integration: &crate::INTEGRATION,
            software: "G HUB",
            modifier: "G-Shift",
            start: link::start_engine,
            has_wheel: detect::has_wheel,
            connected: detect::shared_devices,
            known: || devices(&detect::known_gadgets()),
            range: ui::Rotation {
                low: engine::command::MIN_RANGE,
                high: engine::command::MAX_RANGE,
                step: 10,
            },
            force_limits: (10, 35),
            led_order: &[0, 1, 2, 3, 4, 4, 3, 2, 1, 0],
            button_count: config::PRESSABLE as u8,
            button_name: config::button_name,
            special: &onboard::Press::SPECIAL,
        }
    }

    fn update(&mut self, reply: Update) -> Option<ui::Update> {
        Some(match reply {
            Update::Config(cfg) => {
                let config::Config {
                    gadgets,
                    profile,
                    games,
                    macros,
                    ..
                } = *cfg;
                self.current = gadgets;
                let gadgets = self
                    .current
                    .iter_mut()
                    .map(|(id, settings)| {
                        let [second, third] = std::mem::take(&mut settings.more_keys);
                        (
                            id.clone(),
                            ui::GadgetSettings {
                                managed: settings.managed,
                                rotation: settings.rotation,
                                banks: [std::mem::take(&mut settings.keys), second, third],
                            },
                        )
                    })
                    .collect();
                ui::Update::Config(Box::new(ui::Config {
                    gadgets,
                    profile,
                    games,
                    macros,
                }))
            }
            Update::State(state) => {
                let state = *state;
                let capabilities = capabilities(&state.wheel);
                let gadgets = devices(&state.gadgets);
                *detect::last_gadgets() = state.gadgets;
                ui::Update::State(Box::new(ui::State {
                    wheel: state.wheel,
                    capabilities,
                    force_library: state.force_library,
                    hub_running: state.hub_running,
                    hub_autostart: state.hub_autostart,
                    trucks: state.trucks,
                    game: state.game,
                    recent: state.recent,
                    telemetry: state.telemetry,
                    gadgets,
                    error: state.error,
                    wheel_error: state.wheel_error,
                }))
            }
            Update::Live(live) => ui::Update::Live(ui::Live {
                report: live.report.map(|r| ui::Report {
                    wheel: r.wheel,
                    gas: r.gas,
                    brake: r.brake,
                    clutch: r.clutch,
                    buttons: config::pressed(&r),
                }),
                leds: live.leds,
                turn_wheel: live.turn_wheel,
                engine: live.engine,
            }),
            Update::Reading(..) => return None,
        })
    }

    fn send(&self, command: ui::Command) {
        use ui::Command as Action;
        let command = match command {
            // Silnik obsługuje profile urządzeń i stan autostartu osobno.
            Action::Config {
                profile,
                games,
                macros,
            } => Command::Config(Box::new(config::Config {
                profile,
                games,
                macros,
                ..Default::default()
            })),
            Action::Gadget(id, connection, change) => {
                let current = self.current.get(&id).cloned().unwrap_or_default();
                let [keys, second, third] = change.banks;
                let settings = gadget::GadgetSettings {
                    managed: change.managed,
                    rotation: change.rotation,
                    keys,
                    more_keys: [second, third],
                    ..current
                };
                Command::Gadget(id, connection, Box::new(settings))
            }
            Action::Onboard(id, connection, change) => {
                let Some(order) = order(&detect::last_gadgets(), &id, connection, change) else {
                    return;
                };
                Command::Onboard(id, connection, order)
            }
            Action::HubAutostart(on) => Command::HubAutostart(on),
            Action::TruckPlugin(on) => Command::TruckPlugin(on),
            Action::Viewing(on) => Command::Viewing(on),
            Action::Force(kind, power) => Command::Force(kind, power),
            Action::StopForce => Command::StopForce,
            Action::TestLeds => Command::TestLeds,
            Action::Quit => Command::Quit,
        };
        self.link.send(command);
    }
}

fn notice(advice: ui::Advice) -> &'static str {
    use ui::Advice::*;
    match advice {
        ShiftLayer => ngine_core::t!("life.buttons.shift"),
        ShiftHint => ngine_core::t!("life.buttons.shift_hint"),
        ForceLibrary => ngine_core::t!("life.force.library"),
        MissingLibrary => ngine_core::t!("life.force.library_missing"),
        ForceLimits => ngine_core::t!("life.force.limit"),
        AssignableKeys => ngine_core::t!("life.gadgets.gkeys"),
        KeyOwnership => ngine_core::t!("life.gadgets.gkeys_hint"),
        Managed => ngine_core::t!("life.gadgets.manage_hint"),
        Backup => ngine_core::t!("life.memory.backup"),
        Onboard => ngine_core::t!("life.memory.help"),
        NoProfiles => ngine_core::t!("life.memory.locked_empty"),
        LockedFormat => ngine_core::t!("life.memory.locked_format"),
        Conflict => ngine_core::t!("life.panel.conflict"),
        StartupConflict => ngine_core::t!("life.program.hub_hint"),
        FirmwareUpdates => ngine_core::t!("life.program.hub_keep"),
        Startup => ngine_core::t!("life.program.hub_start"),
        WheelStartup => ngine_core::t!("life.wheel.autostart_hint"),
        Drivers => ngine_core::t!("life.wheel.hub_keep"),
        Switching => ngine_core::t!("life.wheel.switching"),
        Calibrate => ngine_core::t!("life.wheel.turn"),
    }
}

fn capabilities(connection: &engine::Connection) -> Option<ui::Wheel> {
    let engine::Connection::Ready { name, .. } = connection else {
        return None;
    };
    engine::WHEELS
        .iter()
        .find(|m| m.name == name)
        .map(|m| ui::Wheel {
            axes: m.axes.is_some(),
            leds: m.leds,
        })
}

fn devices(devices: &[gadget::Gadget]) -> Vec<ui::Gadget> {
    devices
        .iter()
        .filter_map(|g| {
            Some(ui::Gadget {
                id: g.id.clone(),
                instance: g.instance.clone(),
                connection: g.connection,
                name: g.name.clone(),
                kind: detect::device_kind(g.kind)?,
                dpi: g.dpi.is_some(),
                rotation: g.rotation.map(|r| {
                    (
                        ui::Rotation {
                            low: r.low,
                            high: r.high,
                            step: 10,
                        },
                        r.value,
                    )
                }),
                buttons: g
                    .buttons
                    .iter()
                    .map(|b| ui::Button {
                        number: b.number,
                        name: b.name.clone(),
                    })
                    .collect(),
                banks: g.banks,
                onboard: g.onboard.as_ref().map(memory),
                shape: engine::lights::shape(g).map(|(_, shape)| shape),
                error: g.error.clone(),
                refuses_colors: g.refuses_colors,
            })
        })
        .collect()
}

fn memory(m: &onboard::Onboard) -> ui::Onboard {
    ui::Onboard {
        profiles: m
            .profiles
            .iter()
            .map(|p| ui::Stored {
                unreadable: p.unreadable,
                on: p.on,
                name: p.name.clone(),
                rate: p.rate,
                wired: p.wired,
                dpi: p.dpi,
                usual: p.usual,
                shift: p.shift,
                buttons: p.buttons.iter().copied().map(press).collect(),
                shifted: p.shifted.iter().copied().map(press).collect(),
            })
            .collect(),
        sectors: m.sectors.clone(),
        active: m.active,
        shift: m.shift,
        backup: m.backup,
        names: m.names(),
        lock: m.lock.map(|lock| match lock {
            onboard::Lock::Empty => ui::Lock::Empty,
            onboard::Lock::Format => ui::Lock::Format,
        }),
    }
}
fn press(p: onboard::Press) -> ui::Press {
    use onboard::Press as P;
    match p {
        P::Key { modifiers, usage } => ui::Press::Key { modifiers, usage },
        P::Mouse(n) => ui::Press::Mouse(n),
        P::Media(n) => ui::Press::Media(n),
        P::Special(n) => ui::Press::Special(n),
        P::Nothing => ui::Press::Nothing,
        P::Other(_) => ui::Press::Other,
    }
}

fn apply(edited: &[ui::Press], current: &mut [onboard::Press]) -> Option<()> {
    use ui::Press as P;
    if edited.len() != current.len() {
        return None;
    }
    for (p, value) in edited.iter().zip(current) {
        *value = match *p {
            P::Key { modifiers, usage } => onboard::Press::Key { modifiers, usage },
            P::Mouse(n) => onboard::Press::Mouse(n),
            P::Media(n) => onboard::Press::Media(n),
            P::Special(n) => onboard::Press::Special(n),
            P::Nothing => onboard::Press::Nothing,
            P::Other if matches!(value, onboard::Press::Other(_)) => continue,
            P::Other => return None,
        }
    }
    Some(())
}

fn order(
    devices: &[gadget::Gadget],
    id: &str,
    connection: u64,
    change: ui::OnboardOrder,
) -> Option<engine::OnboardOrder> {
    let mut candidates = devices.iter().filter(|g| g.id == id);
    let g = candidates.next()?;
    if candidates.next().is_some() || g.connection != connection {
        return None;
    }
    let m = g.onboard.as_ref().filter(|m| m.lock.is_none())?;
    match change {
        ui::OnboardOrder::Restore => m.backup.then_some(engine::OnboardOrder::Restore),
        ui::OnboardOrder::Save(target, edit) => {
            if m.target(target.number) != Some(target) {
                return None;
            }
            let before = m.profiles.get(usize::from(target.number))?;
            let mut stored = before.clone();
            stored.on = edit.on;
            stored.name = edit.name;
            stored.shift = edit.shift;
            apply(&edit.buttons, &mut stored.buttons)?;
            apply(&edit.shifted, &mut stored.shifted)?;
            (stored.trouble().is_none() && stored.fits_buttons(before))
                .then(|| engine::OnboardOrder::Save(target, Box::new(stored)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mouse() -> gadget::Gadget {
        gadget::Gadget {
            id: "A".into(),
            connection: 42,
            kind: gadget::Kind::Mouse,
            onboard: Some(onboard::Onboard {
                sectors: vec![7],
                profiles: vec![onboard::Stored {
                    on: true,
                    name: "Copy".into(),
                    dpi: [400, 800, 0, 0, 0],
                    snapping: Some(true),
                    buttons: vec![
                        onboard::Press::Mouse(1),
                        onboard::Press::Other([0xd1, 2, 3, 4]),
                    ],
                    light: Some(gadget::Light::default()),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn change() -> ui::OnboardOrder {
        let mut m = memory(&mouse().onboard.unwrap());
        let target = m.target(0).unwrap();
        m.profiles[0].name = "Edited".into();
        ui::OnboardOrder::Save(target, Box::new(m.profiles.remove(0)))
    }

    #[test]
    fn memory_keeps_opaque_buttons_and_unedited_fields() {
        let g = mouse();
        let engine::OnboardOrder::Save(_, saved) =
            order(std::slice::from_ref(&g), "A", 42, change()).unwrap()
        else {
            panic!()
        };
        let mut expected = g.onboard.unwrap().profiles.remove(0);
        expected.name = "Edited".into();
        assert_eq!(*saved, expected);
    }

    #[test]
    fn memory_rejects_replaced_locked_or_ambiguous_devices() {
        assert_eq!(order(&[mouse()], "A", 43, change()), None);
        assert_eq!(order(&[mouse()], "B", 42, change()), None);
        assert_eq!(order(&[mouse(), mouse()], "A", 42, change()), None);
        let mut replacement = mouse();
        replacement.onboard.as_mut().unwrap().sectors[0] = 4;
        assert_eq!(order(&[replacement], "A", 42, change()), None);
        let mut locked = mouse();
        locked.onboard.as_mut().unwrap().lock = Some(onboard::Lock::Empty);
        assert_eq!(order(&[locked], "A", 42, change()), None);
    }

    #[test]
    fn memory_validation_agrees_with_the_hardware_writer() {
        let mut m = mouse().onboard.unwrap();
        for left in [false, true] {
            for shift in [0, 1, 2, u8::MAX] {
                m.profiles[0].buttons[0] = if left {
                    onboard::Press::Mouse(1)
                } else {
                    onboard::Press::Nothing
                };
                m.profiles[0].shift = shift;
                let visible = memory(&m);
                let trouble = visible.profiles[0].trouble();
                assert_eq!(trouble, m.profiles[0].trouble());
                assert_eq!(trouble.is_none(), left && shift < 2);
            }
        }
    }

    #[test]
    fn wheel_models_declare_their_own_capabilities() {
        for model in engine::WHEELS {
            let ready = engine::Connection::Ready {
                name: model.name.into(),
                live: model.report,
            };
            assert_eq!(
                capabilities(&ready),
                Some(ui::Wheel {
                    axes: model.axes.is_some(),
                    leds: model.leds
                })
            );
        }
        assert_eq!(capabilities(&engine::Connection::Absent), None);
    }
}
