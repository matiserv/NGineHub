//! Serce silnika: jeden wątek, który zna ustawienia i stan, a całą resztą
//! steruje przez kolejki.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use steelngine_core::config::{Action, Config, Denoiser, Headset, Mouse, program_key};
use steelngine_core::ipc::Server;
use steelngine_core::oled::{Live, Stats, Track};
use steelngine_core::{
    Command, Device, Meters, Panel, State, Update, cable, catalog, keyboards, lamps, mice, nova,
};

use crate::devices::{headset, keyboard, lamp, mouse, station};
use crate::display::{self, Displays};
use crate::gamesense::{self, GameSense};
use crate::graph::{Graph, Report};
use crate::lights::{self, Scene, Typing};
use crate::macros::{Keys, Runner, Signal};
use crate::tray;
use crate::wasapi::{self, Role};
use crate::watch::{self, Snapshot, Wanted};
use crate::{autostart, sonar, spectrum, system};

pub enum Event {
    Audio(Report),
    Station(station::Event),
    Headset(headset::Event),
    /// Numer USB podłączonego modelu.
    Keyboard(Option<u16>),
    Mouse(mouse::Event),
    Lamp(Option<u16>),
    /// Panel się połączył i czeka na wiadomości.
    Joined(SyncSender<Update>),
    Panel(Command),
    Seen(Box<Snapshot>),
    Keys(Signal),
    GameEvent,
    ToggleMic,
    Quit,
}

#[derive(Clone, Copy)]
struct Worn {
    /// W procentach. Ekran OLED przelicza je na osiem kresek.
    battery: Option<u8>,
    charging: bool,
    muted: bool,
}

struct MutedDevice {
    id: String,
    restore_unmuted: bool,
}

impl MutedDevice {
    fn new(id: String, before: anyhow::Result<bool>) -> Self {
        Self {
            id,
            // Jeżeli odczyt zawiódł, nie wolno zakładać, że mikrofon był otwarty.
            restore_unmuted: matches!(before, Ok(false)),
        }
    }

    fn restore(self) {
        if self.restore_unmuted {
            let _ = wasapi::set_mute(&self.id, false);
        }
    }
}

const SETTLE: Duration = Duration::from_millis(400);
const METERS: Duration = Duration::from_millis(50);

pub struct App {
    config: Config,
    path: PathBuf,
    /// Zmienione ustawienia czekają na zapis, aż suwak się zatrzyma.
    save_at: Option<Instant>,
    state: State,
    sent: State,
    graph: Graph,
    station: Sender<station::Command>,
    keyboard: Sender<keyboard::Command>,
    mouse: Sender<mouse::Command>,
    lamp: Sender<lamp::Command>,
    headset: Sender<headset::Command>,
    headset_sent: Option<Headset>,
    lights: Sender<lights::Command>,
    scene: Scene,
    mouse_applied: BTreeMap<u64, Mouse>,
    mouse_at: Option<Instant>,
    runner: Runner,
    keys: Keys,
    /// Wciśnięty klawisz rozmowy.
    talking: bool,
    muted_device: Option<MutedDevice>,
    /// Czyszczenie, do którego wraca skrót.
    last_denoiser: Denoiser,
    games: Arc<Mutex<GameSense>>,
    server: Option<gamesense::Running>,
    defaults: Option<Defaults>,
    default_mic: Option<Defaults>,
    display: Displays,
    sound: Arc<spectrum::Shared>,
    typing: Arc<Typing>,
    /// Panel pokazuje podgląd ekranów albo świateł.
    viewing: bool,
    meters_at: Instant,
    meters: Meters,
    track: Option<Track>,
    stats: Stats,
    wanted: Arc<Wanted>,
    panels: Vec<SyncSender<Update>>,
    events: Sender<Event>,
    tray: tray::Handle,
    tray_status: Option<tray::Status>,
    threads: Vec<JoinHandle<()>>,
    lights_thread: Option<JoinHandle<()>>,
}

/// Domyślne urządzenia Windows, które podmieniliśmy.
struct Defaults {
    previous: [Option<String>; 2],
    ours: [String; 2],
}

impl Defaults {
    /// Ustawia nasze urządzenia albo, gdy nic nie chcemy, przywraca poprzednie.
    /// `real` to prawdziwe urządzenie, bo kabel bez silnika to cisza.
    fn swap(
        slot: &mut Option<Self>,
        wanted: Option<[String; 2]>,
        current: fn(Role) -> anyhow::Result<String>,
        real: &Option<String>,
    ) {
        const ROLES: [Role; 2] = [Role::Main, Role::Chat];
        if slot.as_ref().map(|d| &d.ours) == wanted.as_ref() {
            return;
        }
        let previous = slot.take();
        let Some(ours) = wanted else {
            let Some(defaults) = previous else { return };
            for (id, role) in defaults.previous.iter().zip(ROLES) {
                let cable = id.as_ref().is_none_or(|id| defaults.ours.contains(id));
                if let Some(id) = if cable { real } else { id } {
                    let _ = wasapi::set_default(id, role);
                }
            }
            return;
        };
        let previous = match previous {
            Some(defaults) => defaults.previous,
            None => ROLES.map(|role| current(role).ok()),
        };
        for (id, role) in ours.iter().zip(ROLES) {
            let _ = wasapi::set_default(id, role);
        }
        *slot = Some(Self { previous, ours });
    }
}

pub fn run(server: Server, inbox: Receiver<Event>, events: Sender<Event>, tray: tray::Handle) {
    wasapi::init_thread();
    listen(server, events.clone());
    let mut app = App::new(events, tray);
    app.apply();
    let mut next_frame = Instant::now();
    loop {
        let wait = next_frame.saturating_duration_since(Instant::now());
        match inbox.recv_timeout(wait) {
            Ok(Event::Quit) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(event) => app.handle(event),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if Instant::now() >= next_frame {
            next_frame = Instant::now() + app.tick();
        }
        app.publish();
    }
    app.shut_down();
}

/// Przyjmuje połączenia panelu.
fn listen(server: Server, events: Sender<Event>) {
    thread::spawn(move || {
        while let Ok((mut tx, mut rx)) = server.accept() {
            let (queue, updates) = sync_channel::<Update>(64);
            if events.send(Event::Joined(queue)).is_err() {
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
                while let Ok(Some(command)) = rx.recv::<Command>() {
                    if events.send(Event::Panel(command)).is_err() {
                        return;
                    }
                }
            });
        }
    });
}

/// Pierwsze uruchomienie: ustawienia z Sonara i urządzenia, które widać.
fn first_config() -> Config {
    let mut config = Config::default();
    let _ = sonar::import(&sonar::database(), &mut config);
    let pick = |list: Vec<Device>, name: &str| {
        list.into_iter()
            .find(|d| !d.is_virtual && d.name.contains(name))
            .map(|d| d.id)
    };
    config.channels.output = pick(wasapi::outputs().unwrap_or_default(), "Arctis Nova Pro");
    let inputs = wasapi::inputs().unwrap_or_default();
    config.mic.input = pick(inputs.clone(), "QuadCast")
        .or_else(|| pick(inputs, "Arctis Nova Pro"))
        .or_else(|| wasapi::default_input(Role::Chat).ok());
    config
}

impl App {
    fn new(events: Sender<Event>, tray: tray::Handle) -> Self {
        let path = Config::path();
        let known = Config::load(&path);
        let save_at = known.is_none().then(Instant::now);
        // Nieczytelnych ustawień nie nadpisujemy bez śladu.
        if known.is_none() && path.exists() {
            let _ = std::fs::copy(&path, path.with_extension("json.uszkodzone"));
        }
        let config = known.unwrap_or_else(|| {
            if !path.exists()
                && let Some(old) = Config::legacy(&path)
            {
                return old;
            }
            first_config()
        });

        let send = |events: &Sender<Event>| {
            let events = events.clone();
            move |event| drop(events.send(event))
        };
        let state = State {
            chatmix: (100, 100),
            autostart: autostart::is_on(),
            ..Default::default()
        };
        let audio = Mutex::new(send(&events));
        let report = Arc::new(move |r| audio.lock().unwrap()(Event::Audio(r)));
        let graph = Graph::new(&config, state.chatmix, report);

        let emit = send(&events);
        let (station, station_thread) = station::spawn(move |e| emit(Event::Station(e)));
        let emit = send(&events);
        let (keyboard, keyboard_thread) = keyboard::spawn(move |on| emit(Event::Keyboard(on)));
        let emit = send(&events);
        let (mouse, mouse_thread) = mouse::spawn(move |e| emit(Event::Mouse(e)));
        let emit = send(&events);
        let (lamp, lamp_thread) = lamp::spawn(move |on| emit(Event::Lamp(on)));
        let emit = send(&events);
        let (headset, headset_thread) = headset::spawn(move |e| emit(Event::Headset(e)));
        let games = Arc::new(Mutex::new(GameSense::default()));
        let sound = Arc::new(spectrum::Shared::default());
        let typing = Arc::new(Typing::default());
        let sound_thread = spectrum::spawn(sound.clone());
        let scene = scene(&config, &state);
        let (lights, lights_thread) = lights::spawn(
            keyboard.clone(),
            mouse.clone(),
            lamp.clone(),
            games.clone(),
            sound.clone(),
            typing.clone(),
            scene.clone(),
        );
        let emit = send(&events);
        let runner = Runner::new(move |signal| emit(Event::Keys(signal)));
        let wanted = Arc::new(Wanted::default());
        let watcher = watch::spawn(wanted.clone(), events.clone());

        Self {
            config,
            path,
            save_at,
            sent: state.clone(),
            state,
            graph,
            station,
            keyboard,
            mouse,
            lamp,
            headset,
            headset_sent: None,
            lights,
            scene,
            mouse_applied: BTreeMap::new(),
            mouse_at: None,
            runner,
            keys: Keys::default(),
            talking: false,
            muted_device: None,
            last_denoiser: Denoiser::DeepFilter,
            games,
            server: None,
            defaults: None,
            default_mic: None,
            display: Displays::new(),
            sound,
            typing,
            viewing: false,
            meters_at: Instant::now(),
            meters: Meters::default(),
            track: None,
            stats: Stats::default(),
            wanted,
            panels: Vec::new(),
            events,
            tray,
            tray_status: None,
            threads: vec![
                station_thread,
                keyboard_thread,
                mouse_thread,
                lamp_thread,
                headset_thread,
                watcher,
                sound_thread,
            ],
            lights_thread: Some(lights_thread),
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Audio(report) => match report {
                Report::Channels(health) => self.state.channels = health,
                Report::Mic(health) => self.state.mic = health,
                Report::Denoiser(name, error) => {
                    self.state.denoiser = name.into();
                    self.state.denoiser_error = error;
                }
                Report::Sample(sample) => self.state.sample = sample,
                Report::Effect(state) => self.state.effect = state,
                Report::Voice(state) => self.state.voice = state,
                Report::Programs(programs) => self.state.programs = programs,
            },
            Event::Station(station::Event::Dial(game, chat)) => {
                self.turn_dial((game, chat));
            }
            Event::Station(station::Event::State(state)) => {
                let presence_changed = self.state.nova.is_some() != state.is_some();
                if state.is_none() {
                    // Bez stacji nie ma pokrętła, więc nic nie ściszamy.
                    self.state.chatmix = (100, 100);
                    self.display.forget(Panel::Station);
                }
                self.state.nova = state.map(|s| *s);
                if presence_changed {
                    self.apply();
                    self.follow_headset();
                }
            }
            Event::Headset(state) => {
                if let Some(pid) = state.as_ref().map(|s| s.model)
                    && self.config.adopt_headset(pid)
                {
                    self.config_changed_here();
                }
                self.state.headset = state.map(|s| *s);
                self.follow_headset();
            }
            Event::Keyboard(present) => {
                self.state.keyboard = present;
                self.display.forget(Panel::Keyboard);
                if present.is_some_and(|pid| self.config.adopt_keyboard(pid)) {
                    self.config_changed_here();
                } else {
                    self.apply();
                }
            }
            Event::Mouse(mouse::Event::Battery(session, battery)) => {
                if let Some(mouse) = self.state.mice.iter_mut().find(|m| m.session == session) {
                    mouse.battery = battery;
                    self.selected_mouse();
                }
            }
            Event::Mouse(mouse::Event::Awake(session)) => {
                self.mouse_applied.remove(&session);
                self.mouse_at = Some(Instant::now() + SETTLE);
                let _ = self.lights.send(lights::Command::MouseAwake(session));
            }
            Event::Mouse(mouse::Event::Present(devices)) => {
                self.mouse_applied
                    .retain(|session, _| devices.iter().any(|m| m.session == *session));
                self.state.mice = devices;
                let changed = self.config.attach_mice(&self.state.mice);
                self.selected_mouse();
                if changed {
                    self.config_changed_here();
                } else {
                    self.apply();
                }
            }
            Event::Lamp(present) => {
                self.state.lamp = present;
                if present.is_some_and(|pid| self.config.adopt_lamp(pid)) {
                    self.config_changed_here();
                } else {
                    self.apply();
                }
            }
            Event::Joined(panel) => {
                let _ = panel.try_send(Update::Config(Box::new(self.config.clone())));
                let _ = panel.try_send(Update::State(Box::new(self.state.clone())));
                self.panels.push(panel);
                self.graph.set_preview(true, &self.config);
            }
            Event::Panel(command) => self.command(command),
            Event::Seen(snapshot) => {
                let game = snapshot.foreground;
                let devices = (snapshot.outputs, snapshot.inputs);
                let known = (&self.state.outputs, &self.state.inputs);
                // Nowy kabel mógł mieć już swoją rolę.
                let replugged = known != (&devices.0, &devices.1);
                (self.state.outputs, self.state.inputs) = devices;
                self.state.gg_running = snapshot.gg_running;
                self.state.unknown = snapshot.unknown;
                self.track = snapshot.track;
                self.stats = snapshot.stats;
                self.state.gamesense_games = self.games.lock().unwrap().titles(Instant::now());
                if let Some(game) = game.as_ref().filter(|g| is_user_program(g)) {
                    let recent = &mut self.state.recent;
                    if recent.first() != Some(game) {
                        recent.retain(|known| known != game);
                        recent.insert(0, game.clone());
                        recent.truncate(8);
                    }
                }
                if self.state.game != game || replugged {
                    self.state.game = game;
                    self.apply();
                }
                // Włączone GG mogło blokować serwer zdarzeń z gier.
                self.serve_games();
            }
            Event::Keys(Signal::Taken(names)) => self.state.macro_errors = names,
            Event::Keys(Signal::Talking(on)) => {
                self.talking = on;
                self.apply();
            }
            Event::Keys(Signal::Action(action)) => self.act(action),
            Event::GameEvent => drop(self.lights.send(lights::Command::Wake)),
            Event::ToggleMic => self.act(Action::MuteMic),
            Event::Quit => {}
        }
    }

    fn turn_dial(&mut self, mix: (u8, u8)) {
        if self.state.chatmix != mix {
            self.state.chatmix = mix;
            self.display.dial_moved();
            let config = self.effective();
            self.graph.update(&config, mix);
        }
    }

    /// Pokrętło słuchawek działa, gdy użytkownik oddał je programowi i nie ma
    /// stacji, która ma pierwszeństwo.
    fn follow_headset(&mut self) {
        if self.state.nova.is_some() {
            return;
        }
        let ours = self.state.headset.as_ref().filter(|h| {
            h.connected && self.config.headset.managed && self.config.headset.model == h.model
        });
        self.turn_dial(ours.and_then(|h| h.dial).unwrap_or((100, 100)));
    }

    fn act(&mut self, action: Action) {
        let config = &mut self.config;
        match action {
            Action::MuteMic => config.mic.muted = !config.mic.muted,
            Action::MuteGame => config.channels.game.muted = !config.channels.game.muted,
            Action::MuteChat => config.channels.chat.muted = !config.channels.chat.muted,
            Action::ToggleCleaning if config.mic.denoiser == Denoiser::Off => {
                config.mic.denoiser = self.last_denoiser;
            }
            Action::ToggleCleaning => {
                self.last_denoiser = std::mem::replace(&mut config.mic.denoiser, Denoiser::Off);
            }
            Action::NextPage => return self.display.next_page(),
            Action::PushToTalk => return,
        }
        self.config_changed_here();
    }

    fn selected_mouse(&mut self) {
        let current = self
            .state
            .mice
            .iter()
            .find(|m| Some(&m.instance) == self.config.mouse_instance.as_ref());
        self.state.mouse = current.map(|m| m.pid);
        self.state.mouse_battery = current.and_then(|m| m.battery);
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::SelectMouse(id) => {
                if self.state.mice.iter().any(|m| m.instance == id) && self.config.select_mouse(&id)
                {
                    self.selected_mouse();
                    self.config_changed_here();
                }
            }
            Command::Config(mut config) => {
                // Opóźniona wiadomość z innego panelu nie może przejąć nowo
                // wybranej myszy ani nadpisać profili pozostałych urządzeń.
                if config.mouse_instance != self.config.mouse_instance
                    || config.mouse.model != self.config.mouse.model
                {
                    self.broadcast(Update::Config(Box::new(self.config.clone())));
                    return;
                }
                config
                    .others
                    .mouse_instances
                    .clone_from(&self.config.others.mouse_instances);
                self.config.replace(*config);
                self.save_at = Some(Instant::now() + SETTLE);
                self.apply();
            }
            Command::Nova(setting) => drop(self.station.send(station::Command::Set(setting))),
            Command::Autostart(on) => {
                let _ = autostart::set(on);
                self.state.autostart = autostart::is_on();
            }
            Command::ImportSonar => {
                if sonar::import(&sonar::database(), &mut self.config).is_ok() {
                    self.config_changed_here();
                }
            }
            Command::RecordSample => self.graph.record_sample(),
            Command::PlaySample(kind) => self.graph.play_sample(kind),
            Command::Viewing(on) => {
                self.viewing = on;
                self.want();
            }
            Command::ShowPage(page) => self.display.hold(page),
            Command::Quit => drop(self.events.send(Event::Quit)),
        }
    }

    /// Ustawienia zmienił silnik, więc panel musi się o tym dowiedzieć.
    fn config_changed_here(&mut self) {
        self.save_at = Some(Instant::now() + SETTLE);
        self.apply();
        self.broadcast(Update::Config(Box::new(self.config.clone())));
    }

    fn effective(&self) -> Config {
        let mut config = self.config.for_game(self.state.game.as_deref());
        config.mic.muted = self.software_muted();
        config
    }

    fn software_muted(&self) -> bool {
        self.config.mic.muted || (self.config.has_push_to_talk() && !self.talking)
    }

    /// Włącza tylko te odczyty, z których ktoś korzysta.
    fn want(&self) {
        let needs = display::needs(&self.config, &self.state);
        let dancing = self.scene.lighting().any(|l| l.effect.needs_sound());
        self.wanted
            .music
            .store(needs.music || self.viewing, Relaxed);
        self.wanted
            .stats
            .store(needs.stats || self.viewing, Relaxed);
        let sound = needs.sound || dancing || self.viewing;
        let output = sound
            .then(|| {
                self.config
                    .channels
                    .output
                    .clone()
                    .or_else(|| wasapi::default_output(Role::Main).ok())
            })
            .flatten();
        self.sound.listen_to(output);
    }

    /// Bez kabla programy słyszą prawdziwy mikrofon, więc wyciszamy właśnie jego.
    fn mute_device(&mut self, config: &Config) {
        let mic = &config.mic;
        let wanted = (mic.muted && mic.output.is_none())
            .then(|| mic.input.clone())
            .flatten();
        if wanted.as_ref() == self.muted_device.as_ref().map(|device| &device.id) {
            return;
        }
        if let Some(device) = self.muted_device.take() {
            device.restore();
        }
        if let Some(id) = wanted {
            let before = wasapi::is_muted(&id);
            if wasapi::set_mute(&id, true).is_ok() {
                self.muted_device = Some(MutedDevice::new(id, before));
            }
        }
    }

    /// Rozsyła ustawienia. Każda część sama sprawdza, czy coś się zmieniło.
    fn apply(&mut self) {
        let config = self.effective();
        self.graph.update(&config, self.state.chatmix);
        self.mute_device(&config);

        if self.headset_sent.as_ref() != Some(&config.headset) {
            let command = headset::Command::Apply(Box::new(config.headset.clone()));
            let _ = self.headset.send(command);
            self.headset_sent = Some(config.headset.clone());
            self.follow_headset();
        }
        let scene = scene(&config, &self.state);
        if scene != self.scene {
            self.scene = scene.clone();
            let _ = self.lights.send(lights::Command::Scene(Box::new(scene)));
        }
        if self.state.mice.iter().any(|device| {
            config.mouse_for(&device.instance).is_some_and(|m| {
                m.managed
                    && !m.untouched
                    && self.mouse_applied.get(&device.session) != Some(&hardware(m))
            })
        }) {
            self.mouse_at = Some(Instant::now() + SETTLE);
        }
        let keys = Keys {
            macros: config.macros.clone(),
            shortcuts: config.shortcuts.clone(),
        };
        if keys != self.keys {
            self.keys = keys.clone();
            self.runner.set(keys);
        }
        self.want();
        self.set_defaults(&config);
        self.serve_games();
    }

    fn serve_games(&mut self) {
        let wanted = self.config.gamesense && !self.state.gg_running;
        if !wanted {
            if self.server.take().is_some() {
                self.games.lock().unwrap().clear();
            }
            self.state.gamesense_error = (self.config.gamesense && self.state.gg_running)
                .then(|| "zamknij SteelSeries GG, bo gry łączą się teraz z nim".into());
        } else if self.server.is_none() {
            let events = self.events.clone();
            let changed = move || drop(events.send(Event::GameEvent));
            match gamesense::start(self.games.clone(), &gamesense::properties_path(), changed) {
                Ok(server) => {
                    self.server = Some(server);
                    self.state.gamesense_error = None;
                }
                Err(error) => self.state.gamesense_error = Some(format!("{error:#}")),
            }
        }
    }

    /// Gra, Czat i czysty mikrofon jako domyślne urządzenia Windows, dopóki
    /// użytkownik tego chce.
    fn set_defaults(&mut self, config: &Config) {
        let channels = &config.channels;
        let target = |device: &Option<String>| device.clone().or(channels.output.clone());
        let wanted = channels
            .take_defaults
            .then(|| {
                Some([
                    target(&channels.game.device)?,
                    target(&channels.chat.device)?,
                ])
            })
            .flatten();
        let current = wasapi::default_output;
        Defaults::swap(&mut self.defaults, wanted, current, &channels.output);

        let mic = &config.mic;
        let cables = cable::find(&self.state.outputs, &self.state.inputs);
        let exit = cables
            .into_iter()
            .find(|cable| mic.take_default && Some(&cable.entrance.id) == mic.output.as_ref())
            .and_then(|cable| cable.exit);
        let wanted = exit.map(|exit| [exit.id.clone(), exit.id]);
        Defaults::swap(
            &mut self.default_mic,
            wanted,
            wasapi::default_input,
            &mic.input,
        );
    }

    fn restore_defaults(&mut self) {
        let config = &self.config;
        let output = &config.channels.output;
        Defaults::swap(&mut self.defaults, None, wasapi::default_output, output);
        Defaults::swap(
            &mut self.default_mic,
            None,
            wasapi::default_input,
            &config.mic.input,
        );
    }

    /// Prace okresowe. Zwraca czas do następnej.
    fn tick(&mut self) -> Duration {
        let now = Instant::now();
        if self.save_at.is_some_and(|at| now >= at) {
            self.save_at = None;
            if let Err(error) = self.config.save(&self.path) {
                eprintln!("ustawienia: {error:#}");
            }
        }
        if self.mouse_at.is_some_and(|at| now >= at) {
            self.mouse_at = None;
            self.apply_mouse();
        }

        let metered = now >= self.meters_at;
        if metered {
            self.meters_at = now + METERS;
            self.meters = self.graph.meters();
        }
        let active = display::Active::new(&self.config, &self.state);
        let live = self.live();
        let games = self.games.clone();
        let games = games.lock().unwrap();
        let (station, keyboard, pace) =
            self.display
                .refresh(&self.config, active, &live, &games, system::idle());
        drop(games);
        if let Some(image) = station {
            let _ = self.station.send(station::Command::Screen(image));
        }
        if let Some(Some(image)) = keyboard {
            let _ = self.keyboard.send(keyboard::Command::Screen(image));
        }

        if self.panels.is_empty() {
            return pace;
        }
        if metered {
            self.broadcast(Update::Meters(self.meters.clone()));
        }
        if self.viewing {
            self.broadcast(Update::Live(Box::new(live)));
            return pace.min(Duration::from_millis(40));
        }
        pace.min(METERS)
    }

    /// Włączone słuchawki, obojętnie z której rodziny.
    fn worn(&self) -> Option<Worn> {
        if let Some(nova) = &self.state.nova {
            return nova.connected.then_some(Worn {
                battery: (!nova::is_wired(nova.model))
                    .then_some((nova.battery.min(8) as u16 * 100 / 8) as u8),
                charging: nova.charging,
                muted: nova.mic_muted,
            });
        }
        let headset = self.state.headset.as_ref().filter(|h| h.connected)?;
        Some(Worn {
            battery: headset.battery,
            charging: headset.charging,
            muted: headset.muted.unwrap_or(false),
        })
    }

    /// Obecny stan wszystkiego, co mogą pokazać ekrany.
    fn live(&self) -> Live {
        let nova = self.state.nova.as_ref();
        let worn = self.worn();
        Live {
            time: system::now(),
            track: self.track.clone(),
            stats: self.stats,
            mix: self.state.chatmix,
            battery: worn
                .and_then(|w| w.battery)
                .map(|p| (p as u16 * 8).div_ceil(100) as u8),
            charging: worn.is_some_and(|w| w.charging),
            spare: nova.map(|n| n.spare),
            mic_muted: self.software_muted() || worn.is_some_and(|w| w.muted),
            mic_level: (self.meters.mic_out / 60.0 + 1.0).clamp(0.0, 1.0),
            spectrum: self.sound.bands(),
            keys: self.typing.keys.load(Relaxed),
            pace: self.typing.pace.load(Relaxed) as u16,
        }
    }

    fn apply_mouse(&mut self) {
        let config = self.effective();
        for device in &self.state.mice {
            let Some(mouse) = config.mouse_for(&device.instance) else {
                continue;
            };
            if !mouse.managed || mouse.untouched || mouse.model != mice::family(device.pid) {
                continue;
            }
            let settings = hardware(mouse);
            if self.mouse_applied.get(&device.session) != Some(&settings) {
                let command = mouse::Command::Apply(device.session, Box::new(settings.clone()));
                if self.mouse.send(command).is_ok() {
                    self.mouse_applied.insert(device.session, settings);
                }
            }
        }
    }

    fn publish(&mut self) {
        if self.state != self.sent {
            self.sent = self.state.clone();
            self.broadcast(Update::State(Box::new(self.state.clone())));
        }
        // Wyciszenie klawiszem zmienia konfigurację, ale niekoniecznie State.
        let worn = self.worn();
        let status = tray::Status {
            connected: worn.is_some(),
            battery: worn.and_then(|w| Some((w.battery?, w.charging))),
            mouse: self.state.mouse_battery,
            muted: self.config.mic.muted,
            push_to_talk: self.config.has_push_to_talk() && !self.talking,
            hardware_muted: worn.is_some_and(|w| w.muted),
        };
        if self.tray_status.replace(status) != Some(status) {
            self.tray.show(status);
        }
    }

    fn broadcast(&mut self, update: Update) {
        let vital = !matches!(update, Update::Meters(_) | Update::Live(_));
        let before = self.panels.len();
        self.panels
            .retain(|panel| match panel.try_send(update.clone()) {
                Ok(()) => true,
                // Panel, który nie nadąża z odbiorem, połączy się od nowa.
                Err(TrySendError::Full(_)) => !vital,
                Err(TrySendError::Disconnected(_)) => false,
            });
        if before > 0 && self.panels.is_empty() {
            self.graph.set_preview(false, &self.config);
            self.viewing = false;
            self.display.hold(None);
            self.want();
        }
    }

    fn shut_down(mut self) {
        if self.save_at.is_some() {
            let _ = self.config.save(&self.path);
        }
        if let Some(device) = self.muted_device.take() {
            device.restore();
        }
        self.wanted.stop.store(true, Relaxed);
        self.sound.stop();
        self.server.take();
        self.restore_defaults();
        self.graph.stop();
        // Światła gasną pierwsze, żeby nie nadpisały powrotu do pamięci.
        let _ = self.lights.send(lights::Command::Quit);
        if let Some(thread) = self.lights_thread.take() {
            let _ = thread.join();
        }
        let _ = self.station.send(station::Command::Quit);
        let _ = self.keyboard.send(keyboard::Command::Quit);
        let _ = self.mouse.send(mouse::Command::Quit);
        let _ = self.lamp.send(lamp::Command::Quit);
        let _ = self.headset.send(headset::Command::Quit);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Programy, dla których profil gry ma sens.
fn is_user_program(exe: &str) -> bool {
    const OWN: &[&str] = &[
        "nginehub",
        "lifengine",
        "lifengine-engine",
        "hyperngine",
        "steelngine",
        "steelngine-engine",
        "explorer",
        "searchhost",
        "startmenuexperiencehost",
        "shellexperiencehost",
    ];
    !OWN.contains(&program_key(exe).as_str())
}

pub(super) fn scene(config: &Config, state: &State) -> Scene {
    let keyboard = state.keyboard.and_then(keyboards::find);
    let lamp = state.lamp.and_then(lamps::find);
    let known = |pid| config.trust_models || catalog::is_verified(pid);
    Scene {
        keyboard_pid: state.keyboard,
        lamp_pid: state.lamp,
        keyboard: keyboard
            .map(|_| config.keyboard.lighting.clone())
            .unwrap_or_default(),
        keys: keyboard
            .map(|_| config.keyboard.keys.clone())
            .unwrap_or_default(),
        full: keyboard.is_some_and(|k| k.full),
        mice: state
            .mice
            .iter()
            .filter_map(|device| {
                let profile = mice::find(device.pid)?;
                let settings = config.mouse_for(&device.instance)?;
                if profile.zones.is_empty() || settings.model != mice::family(device.pid) {
                    return None;
                }
                Some(lights::MouseLight {
                    pid: device.pid,
                    instance: device.instance.clone(),
                    session: device.session,
                    lighting: settings.lighting.clone(),
                    spots: profile.spots(),
                    known: known(device.pid),
                })
            })
            .collect(),
        lamp: lamp
            .filter(|m| {
                !m.is_headset() || !steelngine_core::effects::animated(&config.lamp.lighting)
            })
            .map(|_| config.lamp.lighting.clone())
            .unwrap_or_default(),
        lamps: lamp.map_or(0, |l| l.zones),
        keyboard_known: state.keyboard.is_some_and(known),
        lamp_known: state.lamp.is_some_and(known),
        lamp_still: lamp.is_some_and(|l| l.is_headset()),
        count_keys: display::needs(config, state).keys,
        sleep: if keyboard.is_some() || !state.mice.is_empty() || lamp.is_some() {
            config.lights_sleep
        } else {
            0
        },
    }
}

/// Mysz bez świateł, bo te mają własną drogę i nie trafiają do jej pamięci.
fn hardware(mouse: &Mouse) -> Mouse {
    Mouse {
        lighting: Default::default(),
        ..mouse.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::config::Effect;

    #[test]
    fn only_a_previously_open_microphone_may_be_unmuted() {
        let restore = |before| MutedDevice::new("mic".into(), before).restore_unmuted;
        assert!(restore(Ok(false)));
        assert!(!restore(Ok(true)));
        assert!(!restore(Err(anyhow::anyhow!("odłączony"))));
    }

    #[test]
    fn disconnected_devices_do_not_drive_rgb_animation_or_input_polling() {
        let mut config = Config::default();
        config.lights_sleep = 3;
        config.keyboard.lighting.effect = Effect::Wave;
        config.mouse.lighting.effect = Effect::Wave;
        config.lamp.lighting.effect = Effect::Wave;
        let disconnected = scene(&config, &State::default());
        assert_eq!(disconnected.keyboard.effect, Effect::Device);
        assert!(disconnected.mice.is_empty());
        assert_eq!(disconnected.lamp.effect, Effect::Device);
        assert_eq!(disconnected.sleep, 0);
        let state = State {
            keyboard: Some(keyboards::APEX_7_TKL),
            ..Default::default()
        };
        assert_eq!(scene(&config, &state).keyboard.effect, Effect::Wave);
    }
}
