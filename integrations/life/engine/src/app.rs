//! Serce silnika: ustawienia, stan i rozmowa z oknem.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::Result;
use lifengine_core::config::Config;
use lifengine_core::gadget::Gadget;
use lifengine_core::ipc::Server;
use lifengine_core::{Command, Connection, ForceTest, Live, State, Update};
use lifengine_device::force::Force;
use lifengine_device::{system, wheel};

use crate::autostart;
use crate::gadgets::Gadgets;
use crate::input::Input;
use crate::telemetry::Telemetry;
use crate::trucks;
use crate::watch::{self, Seen};
use crate::wheel::{Order, Wheel};
use ngine_tray::engine::{self as tray, Accessory, Status};

/// Po takiej ciszy zmienione ustawienia trafiają na dysk.
const SAVE_AFTER: Duration = Duration::from_millis(600);
/// Ile ostatnich programów proponujemy jako gry.
const RECENT: usize = 8;
/// Po takim obrocie próba siły gaśnie, w stopniach. Rozpędem kierownica
/// dojeżdża jeszcze o 10 do 30.
const FORCE_TURN: f32 = 45.0;

pub enum Event {
    Joined(usize, Sender<Update>),
    Left(usize),
    Command(usize, Command),
    Seen(Seen),
    Wheel(Connection),
    Gadgets(Vec<Gadget>),
    Live(Live),
    /// Gra, która podaje obroty.
    Telemetry(Option<String>),
    /// Koniec próby siły, z powodem, jeśli się nie udała.
    ForceDone(Arc<AtomicBool>, Option<String>),
    Quit,
}

struct App {
    config: Config,
    state: State,
    clients: Vec<Client>,
    seen: Seen,
    wheel: Wheel,
    input: Input,
    telemetry: Telemetry,
    gadgets: Gadgets,
    tray: tray::Handle,
    events: Sender<Event>,
    force: Option<Running>,
    unsaved: Option<Instant>,
}

struct Client {
    id: usize,
    updates: Sender<Update>,
    viewing: bool,
    dpi_owner: Option<Arc<()>>,
}

impl Client {
    fn send(&self, message: &Update) -> bool {
        if self.dpi_owner.is_some() || (matches!(message, Update::Live(_)) && !self.viewing) {
            return true;
        }
        self.updates.send(message.clone()).is_ok()
    }
}

/// Próba siły w osobnym wątku.
struct Running {
    owner: usize,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

pub fn run(
    waiting: Vec<(usize, Sender<Update>)>,
    inbox: Receiver<Event>,
    events: Sender<Event>,
    tray: tray::Handle,
) {
    let config = Config::load(&Config::path());
    let watcher = watch::spawn(events.clone());
    let input = Input::new();
    let telemetry = Telemetry::new(events.clone());
    let wheel = Wheel::new(
        events.clone(),
        input.presses(),
        input.shift(),
        telemetry.revs(),
    );
    let state = State {
        force_library: system::force_library().is_some_and(|path| path.exists()),
        hub_autostart: autostart::hub(),
        ..State::default()
    };
    let gadgets = Gadgets::new(events.clone());
    let mut app = App {
        config,
        state,
        clients: Vec::new(),
        seen: Seen::default(),
        wheel,
        input,
        telemetry,
        gadgets,
        tray,
        events,
        force: None,
        unsaved: None,
    };
    app.apply();
    for (id, updates) in waiting {
        app.handle(Event::Joined(id, updates));
    }
    app.show();
    app.listen(&inbox);
    app.close();
    watcher.stop();
}

impl App {
    fn listen(&mut self, inbox: &Receiver<Event>) {
        loop {
            let next = match self.unsaved {
                Some(at) => inbox.recv_timeout(SAVE_AFTER.saturating_sub(at.elapsed())),
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(Event::Quit | Event::Command(_, Command::Quit)) => return,
                // Podgląd nie zmienia stanu. Nie kopiujemy listy urządzeń i
                // ich profili w każdej klatce ruchu kierownicy.
                Ok(Event::Live(live)) => self.tell(&Update::Live(live)),
                Ok(event) => self.handle(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.unsaved.is_some_and(|at| at.elapsed() >= SAVE_AFTER) {
                self.save();
            }
        }
    }

    fn handle(&mut self, event: Event) {
        let before = self.state.clone();
        match event {
            Event::Joined(id, updates) => {
                let _ = updates.send(Update::Config(Box::new(self.config.clone())));
                let _ = updates.send(Update::State(Box::new(self.state.clone())));
                self.clients.push(Client {
                    id,
                    updates,
                    viewing: false,
                    dpi_owner: None,
                });
            }
            Event::Left(id) => {
                self.clients.retain(|client| client.id != id);
                if self.force.as_ref().is_some_and(|force| force.owner == id) {
                    self.stop_force();
                }
                self.update_viewers();
            }
            Event::Command(id, command) => self.obey(id, command),
            Event::Seen(seen) => self.look(seen),
            Event::Wheel(connection) => {
                if !connection.is_live() {
                    self.stop_force();
                }
                self.state.wheel = connection;
            }
            Event::Gadgets(gadgets) => {
                let renamed = self.config.migrate_gadgets(&gadgets);
                let handed = self.config.hand_over_lights(&gadgets, |key, look| {
                    // Wybór zrobiony już we wspólnym panelu jest nowszy.
                    ngine_core::lights::adopt(key, look).is_ok()
                });
                if renamed || handed {
                    self.unsaved = Some(Instant::now());
                    self.tell(&Update::Config(Box::new(self.config.clone())));
                    self.gadgets
                        .set(self.config.gadgets.clone(), self.config.macros.clone());
                }
                self.state.gadgets = gadgets;
            }
            Event::Telemetry(source) => self.state.telemetry = source,
            Event::ForceDone(stop, error) => {
                // Poprzednia próba mogła skończyć się tuż przed rozpoczęciem nowej.
                if self
                    .force
                    .as_ref()
                    .is_none_or(|running| !Arc::ptr_eq(&running.stop, &stop))
                {
                    return;
                }
                self.stop_force();
                self.state.wheel_error = error;
            }
            Event::Quit | Event::Live(_) => {}
        }
        if self.state != before {
            self.tell(&Update::State(Box::new(self.state.clone())));
            self.show();
        }
    }

    fn update_viewers(&self) {
        self.wheel.order(Order::Viewing(
            self.clients.iter().any(|client| client.viewing),
        ));
    }

    fn obey(&mut self, id: usize, command: Command) {
        match command {
            Command::DpiShift(instance, connection, dpi) => {
                if !self.state.hub_running
                    && let Some(client) = self.clients.iter_mut().find(|client| client.id == id)
                    && client.dpi_owner.is_none()
                {
                    // Closing this IPC connection releases the hold, even after
                    // a panel crash. Only the device thread touches the sensor.
                    let owner = client.dpi_owner.insert(Arc::new(()));
                    self.gadgets
                        .shift(instance, connection, dpi, Arc::downgrade(owner));
                }
            }
            Command::Gadget(target, connection, settings) => {
                if self
                    .config
                    .edit_gadget(&self.state.gadgets, target, connection, *settings)
                {
                    self.unsaved = Some(Instant::now());
                    self.send_config_to_others(id);
                    self.gadgets
                        .set(self.config.gadgets.clone(), self.config.macros.clone());
                }
            }
            Command::Config(mut config) => {
                // Ten znacznik zmienia się wyłącznie po udanej zmianie w rejestrze.
                config.hub_disabled = self.config.hub_disabled;
                // Inne okno mogło w międzyczasie zmienić DPI lub światła.
                // Tylko usunięcie makra dotyczy także profili urządzeń.
                config.gadgets = std::mem::take(&mut self.config.gadgets);
                for old in &self.config.macros {
                    if !config.macros.iter().any(|entry| entry.id == old.id) {
                        for settings in config.gadgets.values_mut() {
                            settings.forget_macro(old.id);
                        }
                    }
                }
                let config = config.checked();
                let game = selected_after_edit(&self.config, &config, &self.seen, self.state.game);
                if game != self.state.game || config.profile.range != self.config.profile.range {
                    self.stop_force();
                }
                self.config = config;
                self.unsaved = Some(Instant::now());
                self.state.game = game;
                self.send_config_to_others(id);
                self.apply();
            }
            Command::HubAutostart(on) => {
                match autostart::set_hub(on) {
                    Ok(()) => {
                        self.config.hub_disabled = !on;
                        self.unsaved = Some(Instant::now());
                        self.tell(&Update::Config(Box::new(self.config.clone())));
                        self.state.error = None;
                    }
                    Err(error) => {
                        self.state.error = Some(ngine_core::t!("life.error.hub_start"));
                    }
                }
                self.state.hub_autostart = autostart::hub();
            }
            Command::TruckPlugin(on) => {
                self.state.wheel_error = trucks::set(on).err().map(|error| format!("{error:#}"));
                self.state.trucks = trucks::list();
            }
            Command::Viewing(on) => {
                if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
                    client.viewing = on;
                    self.update_viewers();
                }
            }
            Command::Force(test, percent) => self.try_force(id, test, percent),
            Command::StopForce => {
                self.stop_force();
                // W grze zatrzymanie sił zabrałoby jej siłę zwrotną.
                if self.state.game.is_none() {
                    self.wheel.order(Order::StopForces);
                }
            }
            Command::TestLeds => self.wheel.order(Order::TestLeds),
            Command::Onboard(gadget, connection, order) => {
                self.gadgets.onboard(gadget, connection, order)
            }
            Command::Read(question, instance) => {
                if let Some(client) = self.clients.iter().find(|client| client.id == id) {
                    self.gadgets
                        .read(question, instance, client.updates.clone());
                }
            }
            // Pełna sesja przekazuje stan już przy Event::Joined.
            Command::Activate | Command::Probe | Command::Quit => {}
        }
    }

    fn send_config_to_others(&mut self, sender: usize) {
        if self.clients.len() > 1 {
            let update = Update::Config(Box::new(self.config.clone()));
            self.clients
                .retain(|client| client.id == sender || client.send(&update));
        }
    }

    /// Wybiera profil według działających programów.
    fn look(&mut self, seen: Seen) {
        self.state.trucks.clone_from(&seen.trucks);
        self.state.hub_running = seen.running.iter().any(|name| name == "lghub_agent.exe");
        let game = choose(&self.config, &seen, self.state.game);
        self.seen = seen;
        if game != self.state.game {
            self.state.game = game;
            self.stop_force();
            self.apply();
        }
        if let Some(name) = &self.seen.foreground
            && self.state.recent.first() != Some(name)
        {
            self.state.recent.retain(|known| known != name);
            self.state.recent.insert(0, name.clone());
            self.state.recent.truncate(RECENT);
        }
    }

    fn apply(&self) {
        let profile = self.config.profile(self.state.game);
        self.input.set(profile.clone(), self.config.macros.clone());
        self.telemetry.watch(self.state.game.is_some());
        self.wheel.order(Order::Apply {
            profile: Box::new(profile.clone()),
            game: self
                .state
                .game
                .and_then(|i| self.config.games.get(i))
                .map(|g| (g.exe.clone(), g.name.clone())),
            bends: self.config.bends_wheel(),
        });
        self.gadgets
            .set(self.config.gadgets.clone(), self.config.macros.clone());
    }

    fn try_force(&mut self, owner: usize, test: ForceTest, percent: u8) {
        self.stop_force();
        self.state.wheel_error = match (&self.state.wheel, self.state.game) {
            (_, Some(_)) => Some(ngine_core::t!("life.error.force_game").into()),
            (Connection::Ready { live: true, .. }, None) => None,
            (Connection::Ready { live: false, .. }, None) => {
                Some(ngine_core::t!("life.error.force_position").into())
            }
            _ => Some(ngine_core::t!("life.error.force_absent").into()),
        };
        if self.state.wheel_error.is_some() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (events, stopping) = (self.events.clone(), stop.clone());
        let range = self.config.profile.range;
        let thread = thread::spawn(move || {
            let error = force_test(test, percent, range, &stopping)
                .err()
                .map(|error| ngine_core::t!("life.error.force"));
            let _ = events.send(Event::ForceDone(stopping, error));
        });
        self.force = Some(Running {
            owner,
            stop,
            thread,
        });
    }

    fn stop_force(&mut self) {
        if let Some(running) = self.force.take() {
            running.stop.store(true, Relaxed);
            let _ = running.thread.join();
            // DirectInput wyłącza sprężynę na czas próby.
            self.wheel.order(Order::Refresh);
        }
    }

    fn save(&mut self) {
        self.unsaved = None;
        if let Err(error) = self.config.save(&Config::path()) {
            self.state.error = Some(ngine_core::t!("life.error.save"));
            self.tell(&Update::State(Box::new(self.state.clone())));
        }
    }

    fn tell(&mut self, update: &Update) {
        self.clients.retain(|client| client.send(update));
    }

    fn show(&self) {
        let game = self.state.game.and_then(|n| self.config.games.get(n));
        self.tray.show(Status::Accessories {
            wheel_ready: self.state.wheel.is_ready(),
            game: game.map(|game| game.name.clone()),
            devices: self
                .state
                .gadgets
                .iter()
                .map(|device| Accessory {
                    name: device.name.clone(),
                    battery: device.battery.map(|battery| battery.label()),
                })
                .collect(),
        });
    }

    fn close(mut self) {
        self.stop_force();
        if self.unsaved.is_some() {
            self.save();
        }
        // Puszcza klawisze, które trzyma przycisk albo makro.
        drop(self.input);
        // Gasi diody i oddaje grom ukryte przyciski.
        drop(self.wheel);
        drop(self.gadgets);
    }
}

/// Przerywa próbę, gdy kierownica obróci się za daleko albo znika z USB.
fn force_test(test: ForceTest, percent: u8, range: u16, stop: &AtomicBool) -> Result<()> {
    let wheel = wheel::Wheel::open()?;
    let start = wheel.ask()?.angle(range);
    if stop.load(Relaxed) {
        return Ok(());
    }
    Force::for_wheel(&wheel)?.play(test, percent, &|| {
        !stop.load(Relaxed)
            && wheel
                .ask()
                .is_ok_and(|report| (report.angle(range) - start).abs() < FORCE_TURN)
    })
}

/// Po usunięciu lub przesunięciu profilu numer na liście może wskazywać inną grę.
fn selected_after_edit(
    before: &Config,
    after: &Config,
    seen: &Seen,
    current: Option<usize>,
) -> Option<usize> {
    let exe = current
        .and_then(|n| before.games.get(n))
        .map(|game| &game.exe);
    let moved = exe.and_then(|exe| {
        after
            .games
            .iter()
            .position(|g| g.exe.eq_ignore_ascii_case(exe))
    });
    choose(after, seen, moved)
}

/// Gra na wierzchu ma pierwszeństwo, potem ta, która już działa.
fn choose(config: &Config, seen: &Seen, now: Option<usize>) -> Option<usize> {
    let same = |n: usize, name: &str| {
        config
            .games
            .get(n)
            .is_some_and(|g| g.on && g.exe.eq_ignore_ascii_case(name))
    };
    let runs = |n: usize| seen.running.iter().any(|name| same(n, name));
    let games = 0..config.games.len();
    let front = seen.foreground.as_ref();
    front
        .and_then(|name| games.clone().find(|n| same(*n, name)))
        .or(now.filter(|n| runs(*n)))
        .or_else(|| games.clone().find(|n| runs(*n)))
}

pub fn accept(server: Server, events: Sender<Event>) {
    thread::spawn(move || {
        let mut next = 0usize;
        while let Ok((mut tx, mut rx)) = server.accept() {
            let id = next;
            next = next.wrapping_add(1);
            let (client, updates) = channel::<Update>();
            if events.send(Event::Joined(id, client)).is_err() {
                return;
            }
            thread::spawn(move || {
                while let Ok(update) = updates.recv() {
                    if tx.send(&update).is_err() {
                        return;
                    }
                }
            });
            let events = events.clone();
            thread::spawn(move || {
                while let Ok(Some(command)) = rx.recv() {
                    if events.send(Event::Command(id, command)).is_err() {
                        return;
                    }
                }
                let _ = events.send(Event::Left(id));
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use lifengine_core::config::{Game, Profile};

    #[test]
    fn background_clients_do_not_receive_wheel_frames() {
        let (updates, inbox) = channel();
        let mut client = Client {
            id: 1,
            updates,
            viewing: false,
            dpi_owner: None,
        };
        let frame = Update::Live(Live::default());
        assert!(client.send(&frame));
        assert!(inbox.try_recv().is_err());
        client.viewing = true;
        assert!(client.send(&frame));
        assert_eq!(inbox.try_recv().unwrap(), frame);
    }

    #[test]
    fn the_game_in_front_wins_and_a_running_one_stays() {
        let game = |exe: &str, on| Game {
            name: exe.into(),
            exe: exe.into(),
            on,
            profile: Profile::for_game(),
        };
        let config = Config {
            games: vec![
                game("acs.exe", true),
                game("eurotrucks2.exe", true),
                game("x.exe", false),
            ],
            ..Config::default()
        };
        let seen = |running: &[&str], front: &str| Seen {
            running: running.iter().map(|s| s.to_string()).collect(),
            foreground: Some(front.into()),
            trucks: Vec::new(),
        };
        let both = ["acs.exe", "eurotrucks2.exe"];
        assert_eq!(
            choose(&config, &seen(&both, "EuroTrucks2.exe"), Some(0)),
            Some(1)
        );
        assert_eq!(
            choose(&config, &seen(&both, "explorer.exe"), Some(1)),
            Some(1)
        );
        assert_eq!(
            choose(&config, &seen(&["acs.exe"], "explorer.exe"), Some(1)),
            Some(0)
        );
        assert_eq!(choose(&config, &seen(&["x.exe"], "x.exe"), None), None);
        let mut edited = config.clone();
        edited.games.swap(0, 1);
        let background = seen(&both, "explorer.exe");
        assert_eq!(
            selected_after_edit(&config, &edited, &background, Some(0)),
            Some(1)
        );
        edited.games.remove(1);
        let ac = seen(&["acs.exe"], "explorer.exe");
        assert_eq!(selected_after_edit(&config, &edited, &ac, Some(0)), None);
    }
}
