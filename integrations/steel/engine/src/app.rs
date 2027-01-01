//! Serce silnika: jeden wątek, który zna ustawienia i stan, a całą resztą
//! steruje przez kolejki.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::audio_tools::remote as audio_editor;
use ngine_core::device::{Error, Setting, Storage};
use ngine_core::layout::Element;
use ngine_core::lights::{self as shared_lights, Look, key as lights_key};
use ngine_core::spectrum;
use steelngine_core::config::{
    Action, ChatMixSource, Config, Denoiser, Effect, Lighting, Mouse, Rgb, program_key,
};
use steelngine_core::ipc::Server;
use steelngine_core::oled::{Live, Stats, Track};
use steelngine_core::packet::Packet;
use steelngine_core::settings::{self, Reading, Request};
use steelngine_core::{
    Command, ConnectedMouse, Device, Meters, Panel, State, Update, cable, catalog, headsets,
    keyboards, lamps, mice, nova,
};

use crate::devices::{
    self, Present, Question, headset, headset_lamp, keyboard, lamp, mouse, station,
};
use crate::display::{self, Displays};
use crate::gamesense::{self, GameSense};
use crate::graph::{Graph, Report};
use crate::lights::{self, Light, Outputs, Scene, Typing};
use crate::macros::{Keys, Runner, Signal};
use crate::wasapi::{self, Role};
use crate::watch::{self, Snapshot, Wanted};
use crate::{sonar, system};
use ngine_tray::engine as tray;

mod osd;

pub enum Event {
    Audio(u64, Report),
    ChatMix(crate::chatmix::Query),
    AudioEditor(audio_editor::Query),
    Station(station::Event),
    Headset(headset::Event),
    Keyboard(Present),
    Mouse(mouse::Event),
    Lamp(Present),
    HeadsetLamp(Present),
    /// Panel się połączył i czeka na wiadomości.
    Joined(SyncSender<Update>),
    Left,
    DialClient(bool),
    DialValue(
        (u8, u8),
        Option<steelngine_core::nova::NovaState>,
        Option<steelngine_core::family::HeadsetState>,
    ),
    Panel(Command),
    DpiShift(String, u16, std::sync::Weak<()>),
    /// Pytanie o ustawienia urządzenia i kolejka tego, kto je zadał.
    Ask(Request, SyncSender<Update>),
    LightsSleep(u16, u16, SyncSender<Update>),
    Answered(Box<Answer>),
    Seen(Box<Snapshot>),
    Keys(Signal),
    GameChanged,
    ClipReader,
    ToggleMic,
    Quit,
}

/// Wynik rozmowy z urządzeniem, zanim zobaczy go panel.
pub struct Answer {
    pid: u16,
    request: Request,
    result: Result<Reading, Error>,
    panel: SyncSender<Update>,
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
    confirmed: bool,
}

impl MutedDevice {
    fn new(id: String, before: anyhow::Result<bool>) -> Self {
        Self {
            id,
            // Jeżeli odczyt zawiódł, nie wolno zakładać, że mikrofon był otwarty.
            restore_unmuted: matches!(before, Ok(false)),
            // Created only after acquire_mute has observed a muted endpoint.
            confirmed: true,
        }
    }

    /// Once the user unmutes in Windows, a later mute belongs to the user.
    fn observe(&mut self, muted: Option<bool>) -> bool {
        self.confirmed = muted == Some(true);
        let released = self.restore_unmuted && muted == Some(false);
        if released {
            self.restore_unmuted = false;
        }
        released
    }

    fn restore(self) {
        if self.restore_unmuted
            && let Ok(muted) = wasapi::is_muted(&self.id)
            && (!muted
                || (wasapi::set_mute(&self.id, false).is_ok()
                    && matches!(wasapi::is_muted(&self.id), Ok(false))))
        {
            let _ = record_mute(&self.id, false);
        }
    }
}

// Failure to journal a restore must never prevent the requested microphone
// mute. Keep ownership in memory for orderly shutdown and verify the endpoint.
fn acquire_mute(
    before: Option<bool>,
    mut record: impl FnMut(bool) -> std::io::Result<()>,
    mute: impl FnOnce() -> bool,
    muted: impl FnOnce() -> bool,
) -> bool {
    if before == Some(true) {
        return true;
    }
    let recorded = before == Some(false) && record(true).is_ok();
    let applied = mute() && muted();
    if !applied && recorded {
        let _ = record(false);
    }
    applied
}

fn record_mute(id: &str, owned: bool) -> std::io::Result<()> {
    let mut ids =
        crate::recovery::load::<std::collections::BTreeSet<String>>("mute")?.unwrap_or_default();
    if owned {
        ids.insert(id.to_owned());
    } else {
        ids.remove(id);
    }
    if ids.is_empty() {
        crate::recovery::clear("mute");
        Ok(())
    } else {
        crate::recovery::save("mute", &ids)
    }
}

const SETTLE: Duration = Duration::from_millis(400);
const METERS: Duration = Duration::from_millis(50);

pub struct App {
    config: Config,
    osd: ngine_core::osd_sources::Publisher,
    path: PathBuf,
    /// Zmienione ustawienia czekają na zapis, aż suwak się zatrzyma.
    save_at: Option<Instant>,
    state: State,
    sent: State,
    graph: Option<Graph>,
    audio_epoch: u64,
    retry_recovery_at: Instant,
    hardware_mix: (u8, u8),
    sdk_mix: crate::chatmix::Overlay,
    dial_enabled: bool,
    clients: usize,
    dial_clients: usize,
    mic_preview: bool,
    station: Sender<station::Command>,
    keyboard: crate::devices::queue::Sender<keyboard::Command>,
    mouse: crate::devices::queue::Sender<mouse::Command>,
    lamp: crate::devices::queue::Sender<lamp::Command>,
    headset_lamp: Sender<headset_lamp::Quit>,
    headset: Sender<headset::Command>,
    lights: Sender<lights::Command>,
    scene: Scene,
    mouse_applied: BTreeMap<u64, Mouse>,
    /// Separate transport receipts from queued changes used for batching.
    mouse_sent: BTreeMap<u64, Vec<u16>>,
    mouse_at: Option<Instant>,
    runner: Option<Runner>,
    keys: Keys,
    /// Wciśnięty klawisz rozmowy.
    talking: bool,
    muted_device: Option<MutedDevice>,
    /// Czyszczenie, do którego wraca skrót.
    last_denoiser: Denoiser,
    games: Arc<Mutex<GameSense>>,
    server: gamesense::Servers,
    league: gamesense::league::League,
    sync_profile: ngine_core::desk::ProfileCache,
    sync_layout: ngine_core::layout::LayoutCache,
    share_game: bool,
    game_frame_at: Option<Instant>,
    defaults: Option<Defaults>,
    default_mic: Option<Defaults>,
    display: Displays,
    /// Ekran albo panel pokazuje widmo dźwięku.
    hears: bool,
    /// Co dostały urządzenia, które zapominają ustawienia po odłączeniu.
    applied: Applied,
    stills: Stills,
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
    tray_status: Option<tray::Audio>,
    threads: Vec<JoinHandle<()>>,
    lights_thread: Option<JoinHandle<()>>,
}

/// Domyślne urządzenia Windows, które podmieniliśmy.
#[derive(serde::Serialize, serde::Deserialize)]
struct Defaults {
    previous: [Option<String>; 3],
    ours: [String; 3],
}

impl Defaults {
    fn restore_target<'a>(
        &'a self,
        index: usize,
        current: Option<&str>,
        real: &'a Option<String>,
    ) -> Option<&'a str> {
        // Jeśli ktoś w międzyczasie przełączył urządzenie w Windows, zostaw je.
        if current != Some(self.ours[index].as_str()) {
            return None;
        }
        self.previous[index]
            .as_ref()
            .filter(|id| !self.ours.contains(id))
            .or(real.as_ref())
            .map(String::as_str)
            .filter(|id| Some(*id) != current)
    }

    /// Ustawia nasze urządzenia albo, gdy nic nie chcemy, przywraca poprzednie.
    /// `real` to prawdziwe urządzenie, bo kabel bez silnika to cisza.
    fn swap(
        key: &str,
        slot: &mut Option<Self>,
        wanted: Option<[String; 2]>,
        current: fn(Role) -> anyhow::Result<String>,
        real: &Option<String>,
    ) {
        const ROLES: [Role; 3] = [Role::Main, Role::Multimedia, Role::Chat];
        let wanted = wanted.map(|[main, chat]| [main.clone(), main, chat]);
        if slot.as_ref().map(|d| &d.ours) == wanted.as_ref() {
            return;
        }
        // Release the previous routing first. A manual change in any one
        // role is the current baseline for the next acquisition.
        if let Some(defaults) = slot.take() {
            let mut ok = true;
            for (index, role) in ROLES.into_iter().enumerate() {
                let Ok(active) = current(role) else {
                    ok = false;
                    continue;
                };
                if let Some(id) = defaults.restore_target(index, Some(&active), real) {
                    ok &= wasapi::set_default(id, role).is_ok()
                        && current(role).is_ok_and(|value| value == id);
                }
            }
            if ok {
                crate::recovery::clear(key);
            } else {
                *slot = Some(defaults);
                return;
            }
        }
        let Some(ours) = wanted else { return };
        // A previous owner may have crashed while the old output was
        // disconnected. Do not lose that baseline or overwrite unreadable data.
        if crate::recovery::pending(key) {
            return;
        }
        let previous_ids = ROLES.map(|role| current(role).ok());
        let next = Self {
            previous: previous_ids,
            ours,
        };
        if next.previous.iter().any(Option::is_none)
            || crate::recovery::save(key, &(&next, real)).is_err()
        {
            return;
        }
        for (id, role) in next.ours.iter().zip(ROLES) {
            let _ = wasapi::set_default(id, role);
        }
        *slot = Some(next);
    }
}

pub(crate) fn restore_roles() {
    restore_unclaimed(false, false, None);
}

fn restore_unclaimed(output_owned: bool, input_owned: bool, held_mic: Option<&str>) {
    for (key, held, current) in [
        (
            "output",
            output_owned,
            wasapi::default_output as fn(Role) -> anyhow::Result<String>,
        ),
        ("input", input_owned, wasapi::default_input),
    ] {
        if !held
            && let Ok(Some((saved, real))) =
                crate::recovery::load::<(Defaults, Option<String>)>(key)
        {
            Defaults::swap(key, &mut Some(saved), None, current, &real);
        }
    }
    if let Ok(Some(ids)) = crate::recovery::load::<std::collections::BTreeSet<String>>("mute") {
        for id in ids {
            if held_mic != Some(id.as_str()) {
                // Only a live owner can undo its own mute. After a crash
                // the same value might belong to the user or push-to-talk.
                // Relinquish this claim without opening the microphone.
                let _ = crate::recovery::save("mic-review", &true);
                let _ = record_mute(&id, false);
            }
        }
    }
}

fn follow_default(config: &mut Config, outputs: &[Device], id: String) -> bool {
    let channels = &config.channels;
    if !channels.follow_default
        || channels.take_defaults
        || channels.output.as_ref() == Some(&id)
        || !outputs.iter().any(|d| d.id == id && !d.is_virtual)
        || cable::use_of(config, &id) != cable::Use::Free
    {
        return false;
    }
    config.channels.output = Some(id);
    true
}

pub fn run(server: Server, inbox: Receiver<Event>, events: Sender<Event>, tray: tray::Handle) {
    wasapi::init_thread();
    listen(server, events.clone());
    let _audio_editor = if crate::audio() && !steelngine_core::ipc::is_apart() {
        crate::recovery::restore();
        crate::chatmix::listen(events.clone());
        let queue = events.clone();
        audio_editor::listen(move |query| queue.send(Event::AudioEditor(query)).is_ok()).ok()
    } else {
        None
    };
    let mut app = App::new(events, tray);
    if !crate::audio() && !steelngine_core::ipc::is_apart() {
        keyboard::listen(app.keyboard.clone());
        let games = Arc::downgrade(&app.games);
        let notify = app.events.clone();
        ngine_core::moments::feed::serve(move |target| {
            let (start, data) = games.upgrade()?.lock().ok()?.moments.request(target);
            if start {
                let _ = notify.send(Event::ClipReader);
            }
            Some(data)
        });
    }
    app.apply();
    let mut next_frame = Instant::now();
    loop {
        let next = app
            .game_frame_at
            .map_or(next_frame, |at| at.min(next_frame));
        let wait = next.saturating_duration_since(Instant::now());
        match inbox.recv_timeout(wait) {
            Ok(Event::Quit) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(event) => app.handle(event),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if app.game_frame_at.is_some_and(|at| Instant::now() >= at) {
            app.publish_game();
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
            if events.send(Event::Joined(queue.clone())).is_err() {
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
                let mut dial = false;
                let mut shift = None;
                while let Ok(Some(command)) = rx.recv::<Command>() {
                    let event = match command {
                        Command::DpiShift { instance, dpi }
                            if !crate::audio() && shift.is_none() =>
                        {
                            let owner = shift.insert(Arc::new(()));
                            Event::DpiShift(instance, dpi, Arc::downgrade(owner))
                        }
                        Command::DpiShift { .. } => continue,
                        Command::MonitorDial if !crate::audio() && !dial => {
                            dial = true;
                            Event::DialClient(true)
                        }
                        Command::MonitorDial => continue,
                        Command::Device(request) => Event::Ask(request, queue.clone()),
                        Command::LightsSleep { before, minutes } => {
                            Event::LightsSleep(before, minutes, queue.clone())
                        }
                        command => Event::Panel(command),
                    };
                    if events.send(event).is_err() {
                        return;
                    }
                }
                if dial {
                    let _ = events.send(Event::DialClient(false));
                }
                let _ = events.send(Event::Left);
            });
        }
    });
}

/// The engine is the sole writer. Compare against the live config so a
/// concurrent desktop edit cannot be overwritten by a stale mobile card.
fn store_idle(
    config: &mut Config,
    path: &std::path::Path,
    before: u16,
    minutes: u16,
) -> Result<(), Error> {
    if config.lights_sleep != before {
        return Err(Error::ChangedMeanwhile);
    }
    if minutes > shared_lights::MAX_IDLE_MINUTES {
        return Err(Error::UnexpectedReply);
    }
    let mut next = config.clone();
    next.lights_sleep = minutes;
    next.save(path).map_err(|_| Error::NotConfirmed)?;
    *config = next;
    Ok(())
}

/// Pierwsze uruchomienie: ustawienia z Sonara i urządzenia, które widać.
fn first_config() -> Config {
    let mut config = Config::default();
    let _ = sonar::import(&sonar::database(), &mut config);
    config.audio_enabled = false;
    config.channels.mix_source = ChatMixSource::Slider;
    let pick = |list: Vec<Device>, name: &str| {
        list.into_iter()
            .find(|d| !d.is_virtual && d.name.contains(name))
            .map(|d| d.id)
    };
    config.channels.output = wasapi::default_output(Role::Main)
        .ok()
        .filter(|id| cable::use_of(&config, id) == cable::Use::Free)
        .or_else(|| pick(wasapi::outputs().unwrap_or_default(), "Arctis Nova Pro"));
    let inputs = wasapi::inputs().unwrap_or_default();
    config.mic.input = pick(inputs.clone(), "QuadCast")
        .or_else(|| pick(inputs, "Arctis Nova Pro"))
        .or_else(|| wasapi::default_input(Role::Chat).ok());
    config
}

impl App {
    fn new(events: Sender<Event>, tray: tray::Handle) -> Self {
        let path = if crate::audio() {
            Config::audio_path()
        } else {
            Config::path()
        };
        let known = Config::load(&path);
        let save_at = known.is_none().then(Instant::now);
        // Nieczytelnych ustawień nie nadpisujemy bez śladu.
        if known.is_none() && path.exists() {
            let _ = std::fs::copy(&path, path.with_extension("json.uszkodzone"));
        }
        let config = known.unwrap_or_else(|| {
            if crate::audio() {
                if !path.exists()
                    && let Some(config) = Config::previous_audio()
                {
                    return config;
                }
                first_config()
            } else {
                Config::legacy(&path).unwrap_or_else(|| Config {
                    audio_enabled: false,
                    hardware_only: true,
                    ..Default::default()
                })
            }
        });

        let send = |events: &Sender<Event>| {
            let events = events.clone();
            move |event| drop(events.send(event))
        };
        let state = State {
            volume_review: if crate::audio() {
                crate::sessions::review()
            } else {
                Default::default()
            },
            chatmix: (100, 100),
            gg_running: !crate::audio() && system::gg_running(),
            ..Default::default()
        };
        // An audio-only process has no HID, lighting, OLED or GameSense workers.
        fn hardware<T>(
            workers: &mut Vec<JoinHandle<()>>,
            inactive: impl FnOnce() -> T,
            start: impl FnOnce() -> (T, JoinHandle<()>),
        ) -> T {
            if crate::audio() {
                return inactive();
            }
            let (tx, worker) = start();
            workers.push(worker);
            tx
        }
        let mut threads = Vec::new();
        let emit = send(&events);
        let station = hardware(
            &mut threads,
            || std::sync::mpsc::channel().0,
            || station::spawn(move |e| emit(Event::Station(e))),
        );
        let emit = send(&events);
        let keyboard = hardware(
            &mut threads,
            || crate::devices::queue::channel().0,
            || keyboard::spawn(move |on| emit(Event::Keyboard(on))),
        );
        let emit = send(&events);
        let mouse = hardware(
            &mut threads,
            || crate::devices::queue::channel().0,
            || mouse::spawn(move |e| emit(Event::Mouse(e))),
        );
        let emit = send(&events);
        let lamp = hardware(
            &mut threads,
            || crate::devices::queue::channel().0,
            || lamp::spawn(move |on| emit(Event::Lamp(on))),
        );
        let emit = send(&events);
        let headset_lamp = hardware(
            &mut threads,
            || std::sync::mpsc::channel().0,
            || headset_lamp::spawn(move |on| emit(Event::HeadsetLamp(on))),
        );
        let emit = send(&events);
        let headset = hardware(
            &mut threads,
            || std::sync::mpsc::channel().0,
            || headset::spawn(move |e| emit(Event::Headset(e))),
        );
        let games = Arc::new(Mutex::new(GameSense::default()));
        if !crate::audio()
            && let Ok(root) = ngine_platform::data_dir()
        {
            games
                .lock()
                .unwrap()
                .router
                .enable_recovery(root.join("game-rgb").join("receipts.v1"));
        }
        let typing = Arc::new(Typing::default());
        let scene = scene(&config, &state);
        let outputs = Outputs {
            keyboard: keyboard.clone(),
            mouse: mouse.clone(),
            lamp: lamp.clone(),
        };
        let (lights, lights_thread) = if crate::audio() {
            (std::sync::mpsc::channel().0, None)
        } else {
            let (tx, worker) = lights::spawn(outputs, games.clone(), typing.clone(), scene.clone());
            (tx, Some(worker))
        };
        let runner = None;
        let wanted = Arc::new(Wanted::default());
        threads.push(watch::spawn(wanted.clone(), events.clone()));

        Self {
            config,
            osd: osd::publisher(),
            path,
            save_at,
            sent: state.clone(),
            state,
            graph: None,
            audio_epoch: 0,
            retry_recovery_at: Instant::now() + Duration::from_secs(5),
            hardware_mix: (100, 100),
            sdk_mix: Default::default(),
            dial_enabled: false,
            clients: 0,
            dial_clients: 0,
            mic_preview: false,
            station,
            keyboard,
            mouse,
            lamp,
            headset_lamp,
            headset,
            lights,
            scene,
            mouse_applied: BTreeMap::new(),
            mouse_sent: BTreeMap::new(),
            mouse_at: None,
            runner,
            keys: Keys::default(),
            talking: false,
            muted_device: None,
            last_denoiser: Denoiser::DeepFilter,
            games,
            server: Default::default(),
            league: Default::default(),
            sync_profile: Default::default(),
            sync_layout: Default::default(),
            share_game: false,
            game_frame_at: None,
            defaults: None,
            default_mic: None,
            display: Displays::new(),
            hears: false,
            applied: Applied::default(),
            stills: Stills::default(),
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
            threads,
            lights_thread,
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            // Raporty mogą jeszcze czekać w kolejce po wyłączeniu modułu.
            Event::Audio(epoch, _) if self.graph.is_none() || epoch != self.audio_epoch => {}
            Event::Audio(_, report) => match report {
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
                Report::Volume(program, volume) => {
                    let volumes = &mut self.config.channels.volumes;
                    match volume {
                        Some(volume) => volumes.insert(program, volume),
                        None => volumes.remove(&program),
                    };
                    self.config_changed_here();
                }
                Report::Pending(rows) => self.state.volume_review.disconnected = rows,
            },
            Event::Station(station::Event::Dial(game, chat)) => {
                self.turn_dial((game, chat));
            }
            Event::Station(station::Event::State(state)) => {
                let presence_changed = self.state.nova.is_some() != state.is_some();
                if state.is_none() {
                    // Missing hardware does not issue a centre command.
                    self.display.forget(Panel::Station);
                }
                self.state.nova = state.map(|s| *s);
                if presence_changed {
                    self.apply();
                    self.follow_headset();
                }
            }
            Event::Headset(state) => {
                self.state.headset = state.map(|s| *s);
                self.follow_headset();
            }
            Event::Keyboard(present) => {
                self.applied.forget(self.state.keyboard_id.as_deref());
                self.display.forget(Panel::Keyboard);
                (self.state.keyboard, self.state.keyboard_id) = split(present);
                let (pid, id) = (self.state.keyboard, self.state.keyboard_id.clone());
                if self.hand_over_lights(Element::Keyboard, pid, id) {
                    self.config_changed_here();
                } else {
                    self.apply();
                }
            }
            Event::Mouse(mouse::Event::Battery(session, battery)) => {
                if let Some(mouse) = self.state.mice.iter_mut().find(|m| m.session == session) {
                    mouse.battery = battery;
                    if battery.is_some() {
                        self.state
                            .mouse_samples
                            .insert(session, std::time::SystemTime::now());
                    } else {
                        self.state.mouse_samples.remove(&session);
                    }
                    self.selected_mouse();
                }
            }
            Event::Mouse(mouse::Event::Awake(session)) => {
                self.mouse_applied.remove(&session);
                self.mouse_sent.remove(&session);
                self.publish_profile();
                self.mouse_at = Some(Instant::now() + SETTLE);
                let _ = self.lights.send(lights::Command::MouseAwake(session));
            }
            Event::Mouse(mouse::Event::Applied(session, dpi)) => {
                if self.state.mice.iter().any(|m| m.session == session) {
                    self.mouse_sent.insert(session, dpi);
                    self.publish_profile();
                }
            }
            Event::Mouse(mouse::Event::Present(devices)) => {
                self.state
                    .mouse_samples
                    .retain(|session, _| devices.iter().any(|m| m.session == *session));
                self.mouse_applied
                    .retain(|session, _| devices.iter().any(|m| m.session == *session));
                self.mouse_sent
                    .retain(|session, _| devices.iter().any(|m| m.session == *session));
                self.state.mice = devices;
                let mut changed = self.config.attach_mice(&self.state.mice);
                for mouse in self.state.mice.clone() {
                    let (pid, id) = (Some(mouse.pid), Some(mouse.instance));
                    changed |= self.hand_over_lights(Element::Mouse, pid, id);
                }
                self.selected_mouse();
                if changed {
                    self.config_changed_here();
                } else {
                    self.apply();
                }
            }
            Event::Lamp(present) => {
                let (pid, id) = split(present);
                (self.state.lamp, self.state.lamp_id) = (pid, id.clone());
                if self.hand_over_lights(Element::Mousepad, pid, id) {
                    self.config_changed_here();
                } else {
                    self.apply();
                }
            }
            Event::HeadsetLamp(present) => {
                let (pid, id) = split(present);
                self.state.headset_lamp = pid;
                if self.hand_over_lights(Element::Headset, pid, id) {
                    self.config_changed_here();
                } else {
                    self.apply();
                }
            }
            Event::Left => {
                self.clients = self.clients.saturating_sub(1);
                if self.clients == 0 {
                    self.panels.clear();
                    self.viewing = false;
                    self.preview_mic(false);
                    self.want();
                    if crate::audio() && !self.config.audio_enabled {
                        let _ = self.events.send(Event::Quit);
                    }
                }
            }
            Event::DialClient(on) if !crate::audio() => {
                self.dial_clients = if on {
                    self.dial_clients + 1
                } else {
                    self.dial_clients.saturating_sub(1)
                };
                self.apply();
            }
            Event::DialValue(mix, nova, headset) if crate::audio() && self.dial_enabled => {
                self.state.nova = nova;
                self.state.headset = headset;
                self.turn_dial(mix);
            }
            Event::DialClient(_) | Event::DialValue(..) => {}
            Event::Joined(panel) => {
                self.clients += 1;
                let _ = panel.try_send(Update::Config(Box::new(self.config.clone())));
                let _ = panel.try_send(Update::State(Box::new(self.state.clone())));
                self.panels.push(panel);
            }
            Event::Panel(command) => self.command(command),
            Event::Ask(request, panel) => self.ask(request, panel),
            Event::DpiShift(instance, dpi, owner) => {
                if let Some(mouse) = self.state.mice.iter().find(|m| m.instance == instance) {
                    let _ = self
                        .mouse
                        .send(mouse::Command::Shift(mouse.session, dpi, owner));
                }
            }
            Event::LightsSleep(before, minutes, panel) => {
                let result = if crate::audio() {
                    Err(Error::Unavailable)
                } else {
                    store_idle(&mut self.config, &self.path, before, minutes)
                };
                if result.is_ok() {
                    self.save_at = None;
                    self.apply();
                    self.broadcast(Update::Config(Box::new(self.config.clone())));
                }
                let _ = panel.try_send(Update::LightsSleep(result));
            }
            Event::Answered(answer) => self.answered(*answer),
            Event::AudioEditor(query) => {
                let presets = steelngine_core::eq::ready_made();
                let cables = steelngine_core::cable::find(&self.state.outputs, &self.state.inputs);
                let editor = self.config.audio_enabled.then_some(audio_editor::Editor {
                    channels: &mut self.config.channels,
                    mic: &mut self.config.mic,
                    presets: &presets,
                    custom: &mut self.config.presets,
                    programs: &self.state.programs,
                    outputs: &self.state.outputs,
                    inputs: &self.state.inputs,
                    cables: &cables,
                });
                if query.execute(editor) {
                    self.config_changed_here();
                }
            }
            Event::ChatMix(query) => {
                let before = self.config.channels.balance;
                let reply = query.execute(&mut self.config, self.hardware_mix, &mut self.sdk_mix);
                let balance = self.config.channels.balance;
                let mix = self.sdk_mix.mix(&self.config, self.hardware_mix);
                self.set_mix(mix);
                if balance != before {
                    self.save_at = Some(Instant::now() + SETTLE);
                    self.broadcast(Update::Balance(balance));
                }
                query.respond(reply);
            }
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
                self.display.readings(snapshot.stats_at, snapshot.music_at);
                if crate::audio() && !steelngine_core::ipc::is_apart() {
                    // Monitor even if the microphone was already muted when
                    // requested. Restore ownership and live state are independent.
                    if let Some(device) = &mut self.muted_device {
                        let present = self.state.inputs.iter().any(|d| d.id == device.id);
                        let muted = present.then(|| wasapi::is_muted(&device.id).ok()).flatten();
                        let was_confirmed = device.confirmed;
                        if device.observe(muted) {
                            let _ = record_mute(&device.id, false);
                        }
                        if muted == Some(false) {
                            // A manual unmute wins. When the input reappears
                            // or PTT is holding the gate, reacquire and verify.
                            self.muted_device = None;
                            if was_confirmed && self.config.mic.muted {
                                self.config.mic.muted = false;
                                self.config_changed_here();
                            } else {
                                self.mute_device(&self.effective());
                            }
                        }
                    }
                    if replugged || Instant::now() >= self.retry_recovery_at {
                        self.retry_recovery_at = Instant::now() + Duration::from_secs(5);
                        if !self.config.audio_enabled {
                            crate::recovery::restore();
                        } else {
                            if self.config.channels.output.is_some() {
                                if replugged {
                                    crate::sessions::outputs_changed();
                                }
                            } else {
                                crate::sessions::recover();
                            }
                            restore_unclaimed(
                                self.defaults.is_some(),
                                self.default_mic.is_some(),
                                self.muted_device.as_ref().map(|device| device.id.as_str()),
                            );
                        }
                    }
                }
                // A role can change without any addition to the endpoint list.
                let mut moved = replugged && self.follow_ports();
                if crate::audio()
                    && self.config.channels.follow_default
                    && self.config.audio_enabled
                    && let Ok(id) = wasapi::default_output(Role::Multimedia)
                {
                    moved |= follow_default(&mut self.config, &self.state.outputs, id);
                }
                if moved {
                    self.config_changed_here();
                }
                self.state.gamesense_games = self.games.lock().unwrap().titles(Instant::now());
                if let Some(game) = game.as_ref().filter(|g| is_user_program(g)) {
                    let recent = &mut self.state.recent;
                    if recent.first() != Some(game) {
                        recent.retain(|known| known != game);
                        recent.insert(0, game.clone());
                        recent.truncate(8);
                    }
                }
                if self.state.game != game || (replugged && !moved) {
                    self.state.game = game;
                    self.apply();
                }
                // Włączone GG mogło blokować serwer zdarzeń z gier.
                self.serve_games();
            }
            Event::Keys(Signal::Taken(names)) => self.state.macro_errors = names,
            Event::Keys(Signal::Talking(on)) => {
                if self.config.audio_enabled {
                    self.talking = on;
                    self.apply();
                }
            }
            Event::Keys(Signal::Action(action)) => self.act(action),
            Event::ClipReader => self.serve_games(),
            Event::GameChanged => {
                self.publish_game();
                drop(self.lights.send(lights::Command::Wake));
            }
            Event::ToggleMic => self.act(Action::MuteMic),
            Event::Quit => {}
        }
    }

    /// Raz przenosi światła ze starszego pliku do wspólnego zapisu. Przy
    /// okazji zapamiętuje kolor na wypadek, gdyby plik był potem nieczytelny.
    fn hand_over_lights(
        &mut self,
        element: Element,
        pid: Option<u16>,
        instance: Option<String>,
    ) -> bool {
        let (Some(pid), Some(instance)) = (pid, instance) else {
            return false;
        };
        let key = lights_key(element, &instance);
        let changed = self
            .config
            .hand_over_lights(element, pid, &instance, |look| {
                shared_lights::adopt(&key, look)
            });
        self.still_colour(&instance, pid);
        changed
    }

    fn turn_dial(&mut self, raw: (u8, u8)) {
        if !self.dial_enabled {
            return;
        }
        self.hardware_mix = raw;
        self.set_mix(if crate::audio() {
            self.config.chatmix(raw)
        } else {
            raw
        });
    }

    fn set_mix(&mut self, mix: (u8, u8)) {
        if self.state.chatmix != mix {
            self.state.chatmix = mix;
            self.display.dial_moved();
            let config = self.effective();
            if let Some(graph) = &mut self.graph {
                graph.update(&config, mix);
            }
        }
    }

    /// Pokrętło słuchawek działa, gdy użytkownik oddał je programowi i nie ma
    /// stacji, która ma pierwszeństwo.
    fn follow_headset(&mut self) {
        if self.state.nova.is_some() {
            return;
        }
        let worn = self.state.headset.as_ref().filter(|h| h.connected);
        if let Some(position) = worn.and_then(|h| h.dial) {
            self.turn_dial(position);
        }
    }

    /// Słuchawki albo mikrofon przełożone do innego portu USB to dla Windows
    /// nowe urządzenie. Przepisujemy wybór użytkownika na nie.
    fn follow_ports(&mut self) -> bool {
        let slots = [
            (&mut self.config.channels.output, &self.state.outputs),
            (&mut self.config.mic.input, &self.state.inputs),
        ];
        let mut moved = false;
        for (chosen, present) in slots {
            let Some(id) = chosen.as_ref() else { continue };
            if present.iter().any(|device| device.id == *id) {
                continue;
            }
            if let Some(new) = wasapi::successor(id) {
                *chosen = Some(new);
                moved = true;
            }
        }
        moved
    }

    /// Szuka urządzeń od nowa i jeszcze raz oddaje pokrętło programowi.
    fn refresh_devices(&mut self) {
        devices::look_again();
        self.wanted.devices.store(true, Relaxed);
        drop(self.station.send(station::Command::Refresh));
        drop(self.headset.send(headset::Command::Refresh));
        if let Some(graph) = &mut self.graph {
            graph.reopen();
        }
    }

    fn act(&mut self, action: Action) {
        if !self.config.audio_enabled && action != Action::NextPage {
            return;
        }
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
            Command::ReviewVolume(ngine_core::audio_tools::VolumeChoice::AcknowledgeMic)
                if crate::audio() =>
            {
                crate::recovery::clear("mic-review");
                self.state.volume_review.check_mic = false;
            }
            Command::ReviewVolume(choice) => {
                if crate::audio() {
                    if let Some(graph) = &mut self.graph {
                        graph.stop();
                    }
                    let result =
                        crate::sessions::resolve(choice, self.config.channels.output.as_deref());
                    self.state.volume_review = crate::sessions::review();
                    if let Err(error) = result {
                        self.state.volume_review.failed = true;
                        ngine_core::trace::error("volume review", format_args!("{error:#}"));
                    }
                    if let Some(graph) = &mut self.graph {
                        graph.reopen();
                    }
                }
            }
            Command::SetBalance(value) => {
                if crate::audio() && (-100..=100).contains(&value) {
                    self.sdk_mix.cancel();
                    self.config.channels.balance = value;
                    self.set_mix(self.config.chatmix(self.hardware_mix));
                    self.save_at = Some(Instant::now() + SETTLE);
                    self.broadcast(Update::Balance(value));
                }
            }
            Command::Config(mut config) => {
                let current = self.config.channels.balance;
                if config.channels.balance != current {
                    config.channels.balance = current;
                    self.broadcast(Update::Balance(current));
                }
                // Opóźniona wiadomość z innego panelu nie może przejąć nowo
                // wybranej myszy ani nadpisać profili pozostałych urządzeń.
                if config.mouse_instance != self.config.mouse_instance
                    || config.mouse.model != self.config.mouse.model
                {
                    self.broadcast(Update::Config(Box::new(self.config.clone())));
                    return;
                }
                self.config.replace(*config);
                self.save_at = Some(Instant::now() + SETTLE);
                self.apply();
            }
            // Takie pytania oddziela już wątek połączenia.
            Command::Device(_)
            | Command::MonitorDial
            | Command::LightsSleep { .. }
            | Command::DpiShift { .. } => {}
            Command::ImportSonar => {
                if sonar::import(&sonar::database(), &mut self.config).is_ok() {
                    self.config_changed_here();
                }
            }
            Command::RecordSample => {
                if let Some(graph) = &self.graph {
                    graph.record_sample();
                }
            }
            Command::PlaySample(kind) => {
                if let Some(graph) = &self.graph {
                    graph.play_sample(kind);
                }
            }
            Command::MicPreview(on) => self.preview_mic(on),
            Command::Viewing(on) => {
                self.viewing = on;
                self.want();
            }
            Command::ShowPage(page) => self.display.hold(page),
            Command::Refresh => self.refresh_devices(),
            Command::Quit => drop(self.events.send(Event::Quit)),
        }
    }

    /// Oddaje pytanie wątkowi, który trzyma uchwyt urządzenia.
    fn ask(&mut self, mut request: Request, panel: SyncSender<Update>) {
        let Some(pid) = devices::model_of(&request.instance) else {
            let _ = panel.try_send(Update::Device(Err(Error::Unavailable)));
            return;
        };
        self.complete(&mut request, pid);
        let events = self.events.clone();
        let reply = move |request, result| {
            let answer = Answer {
                pid,
                request,
                result,
                panel,
            };
            let _ = events.send(Event::Answered(Box::new(answer)));
        };
        let question = Question {
            pid,
            still: self.still_colour(&request.instance, pid),
            request,
            reply: Box::new(reply),
        };
        // Wątek kończy się dopiero razem z silnikiem, więc utrata pytania
        // oznacza tylko zamykanie programu.
        match Owner::of(pid) {
            Owner::Station => drop(self.station.send(station::Command::Ask(question))),
            Owner::Headset => drop(self.headset.send(headset::Command::Ask(question))),
            Owner::Keyboard => drop(self.keyboard.send(keyboard::Command::Ask(question))),
            Owner::Mouse => drop(self.mouse.send(mouse::Command::Ask(question))),
            Owner::Pad => drop(self.lamp.send(lamp::Command::Ask(question))),
            Owner::None => question.answer_alone(),
        }
    }

    /// Trwały zapis myszy obejmuje wszystko, co ma w pamięci ulotnej. Dokładamy
    /// więc ustawienia, które różnią się tam od zapisanych.
    fn complete(&self, request: &mut Request, pid: u16) {
        let settings::Action::Write { changed, .. } = &mut request.action else {
            return;
        };
        if mice::find(pid).is_none() || changed.is_empty() {
            return;
        }
        let Some(saved) = self.config.mouse_for(&request.instance) else {
            return;
        };
        let session = self
            .state
            .mice
            .iter()
            .find(|m| m.instance == request.instance);
        let temporary = session.and_then(|m| self.mouse_applied.get(&m.session));
        if saved.needs_reminding() {
            let known = self.config.remembered(&request.instance, pid, None);
            changed.extend(known.values.iter().map(|(setting, _)| setting));
        } else if temporary.is_some_and(|now| now.dpi != saved.dpi) {
            changed.push(Setting::DpiStageCount);
        }
    }

    /// Kolor wybrany przez użytkownika, gdy światła prowadzi program.
    fn still_colour(&mut self, instance: &str, pid: u16) -> Option<Rgb> {
        let (element, _) = catalog::lights(pid)?;
        let key = lights_key(element, instance);
        self.stills.colour(&key, shared_lights::load(&key))
    }

    /// Uzupełnia odczyt o to, czego urządzenie nie podaje, i pamięta udany zapis.
    fn answered(&mut self, answer: Answer) {
        let Answer {
            pid,
            request,
            mut result,
            panel,
        } = answer;
        let id = &request.instance;
        if let Ok(reading) = &mut result
            && reading.apex.is_none()
        {
            let connected = devices::connected_since(id);
            if let settings::Action::Write {
                wanted, changed, ..
            } = &request.action
            {
                self.config
                    .remember(id, pid, reading.profile, wanted, changed);
                if let Some((_, model)) = settings::find(pid) {
                    let written = model.written(wanted, changed);
                    self.applied.add(id, written, connected, Instant::now());
                }
            }
            let memory = self.config.remembered(id, pid, reading.profile);
            let mut values = memory.values;
            values.merge(&reading.values);
            reading.values = values;
            reading.stored = if forgets_everything(pid) {
                self.applied.since(id, connected)
            } else {
                memory.stored
            };
        }
        let changed = result.is_ok() && request.action != settings::Action::Read;
        let _ = panel.try_send(Update::Device(result));
        if changed {
            if let Some(device) = self
                .state
                .mice
                .iter()
                .find(|m| m.instance == request.instance)
            {
                // Mysz ma teraz w pamięci zapisane wartości, nie te z gry.
                self.mouse_applied.remove(&device.session);
                self.mouse_sent.remove(&device.session);
            }
            self.config_changed_here();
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

    fn confirmed_mute(&self) -> bool {
        self.config.mic.output.is_some()
            || self.muted_device.as_ref().is_some_and(|device| {
                device.confirmed && self.config.mic.input.as_ref() == Some(&device.id)
            })
    }

    fn software_muted(&self) -> bool {
        crate::audio()
            && self.config.audio_enabled
            && (self.config.mic.muted || (self.config.has_push_to_talk() && !self.talking))
    }

    /// Włącza tylko te odczyty, z których ktoś korzysta.
    fn want(&mut self) {
        if crate::audio() {
            self.hears = self.viewing;
            spectrum::prefer(self.config.channels.output.clone());
            return;
        }
        let needs = display::needs(&self.config, &self.state);
        let custom = self.display.requested();
        self.wanted
            .music
            .store(needs.music || custom.music || self.viewing, Relaxed);
        self.wanted
            .stats
            .store(needs.stats || custom.stats || self.viewing, Relaxed);
        self.wanted
            .gpu
            .store(needs.gpu || custom.gpu || self.viewing, Relaxed);
        self.hears = needs.sound || custom.sound || self.viewing;
        // Efekty mają tańczyć do tego, co słychać w słuchawkach, a nie do
        // kabla, który bywa wtedy wyjściem domyślnym.
        spectrum::prefer(self.config.channels.output.clone());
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
            if acquire_mute(
                before.as_ref().ok().copied(),
                |owned| {
                    record_mute(&id, owned).inspect_err(|error| {
                        ngine_core::trace::error("microphone recovery", error);
                    })
                },
                || wasapi::set_mute(&id, true).is_ok(),
                || matches!(wasapi::is_muted(&id), Ok(true)),
            ) {
                self.muted_device = Some(MutedDevice::new(id, before));
            } else {
                self.state.mic = ngine_core::audio_tools::Health::Failed(
                    ngine_core::t!("steel.mic.mute_failed").into(),
                );
            }
        }
    }

    fn preview_mic(&mut self, on: bool) {
        self.mic_preview = on;
        if let Some(graph) = &mut self.graph {
            graph.set_preview(on, &self.config);
        }
    }

    fn stop_audio(&mut self) {
        self.talking = false;
        self.restore_defaults();
        if let Some(device) = self.muted_device.take() {
            device.restore();
        }
        // Drop czeka na zwrot głośności sesjom. HID, OLED i widmo RGB
        // działają niezależnie od grafu audio.
        drop(self.graph.take());
        crate::recovery::restore();
        self.state.channels = Default::default();
        self.state.mic = Default::default();
        self.state.denoiser.clear();
        self.state.denoiser_error = None;
        self.state.effect = Default::default();
        self.state.voice = Default::default();
        self.state.sample = Default::default();
        self.state.programs.clear();
        self.meters = Meters::default();
    }

    fn update_audio(&mut self, config: &Config) {
        let dial = if crate::audio() {
            config.audio_enabled && config.channels.mix_source == ChatMixSource::Dial
        } else {
            self.dial_clients > 0
        };
        if self.dial_enabled != dial {
            self.dial_enabled = dial;
            self.hardware_mix = (100, 100);
            let _ = self.station.send(station::Command::Dial(dial));
            let _ = self.headset.send(headset::Command::Dial(dial));
        }
        if !crate::audio() {
            self.state.chatmix = self.hardware_mix;
            return;
        }
        if !dial {
            self.state.nova = None;
            self.state.headset = None;
            self.hardware_mix = (100, 100);
        }
        self.wanted.dial.store(dial, Relaxed);
        let mix = self.sdk_mix.mix(config, self.hardware_mix);
        if mix != self.state.chatmix && config.audio_enabled {
            self.display.dial_moved();
        }
        self.state.chatmix = mix;
        if !config.audio_enabled {
            if self.graph.is_some() {
                self.stop_audio();
                self.broadcast(Update::Meters(self.meters.clone()));
            }
            return;
        }
        if let Some(graph) = &mut self.graph {
            graph.update(config, mix);
        } else {
            self.audio_epoch = self.audio_epoch.wrapping_add(1);
            let epoch = self.audio_epoch;
            let events = self.events.clone();
            let report = Arc::new(move |r| drop(events.send(Event::Audio(epoch, r))));
            let mut graph = Graph::new(config, mix, report);
            graph.set_preview(self.mic_preview, config);
            self.graph = Some(graph);
        }
        self.mute_device(config);
        self.set_defaults(config);
    }

    /// Rozsyła ustawienia. Każda część sama sprawdza, czy coś się zmieniło.
    fn apply(&mut self) {
        let config = self.effective();
        self.update_audio(&config);

        let scene = scene(&config, &self.state);
        if scene != self.scene {
            self.scene = scene.clone();
            let _ = self.lights.send(lights::Command::Scene(Box::new(scene)));
        }
        if !self.mouse_changes(&config).is_empty() {
            self.mouse_at = Some(Instant::now() + SETTLE);
        }
        let keys = Keys {
            macros: if crate::audio() {
                Vec::new()
            } else {
                config.macros.clone()
            },
            // Wyłączony moduł nie rezerwuje klawiszy w Windows ani nie
            // wymusza częstego sprawdzania stanu Push-to-Talk.
            shortcuts: config
                .shortcuts
                .iter()
                .filter(|s| {
                    if crate::audio() {
                        config.audio_enabled && s.action != Action::NextPage
                    } else {
                        s.action == Action::NextPage
                    }
                })
                .cloned()
                .collect(),
        };
        if keys != self.keys {
            self.keys = keys.clone();
            if keys == Keys::default() {
                self.runner = None;
            } else {
                let events = self.events.clone();
                self.runner
                    .get_or_insert_with(|| {
                        Runner::new(move |signal| drop(events.send(Event::Keys(signal))))
                    })
                    .set(keys);
            }
        }
        self.want();
        self.serve_games();
        self.publish_profile();
    }

    fn serve_games(&mut self) {
        if crate::audio() {
            return;
        }
        let profile = self.sync_profile.current();
        let layout = profile.enabled.then(|| self.sync_layout.current());
        let mut rules = ngine_core::game::Rules::from_profile(&profile, layout);
        let sources = rules.sources();
        // A clip session may need the listeners even with RGB disabled.
        // Keep RGB publishing, device access and listener ownership separate.
        let mut listeners = sources;
        if let Some(target) = self.games.lock().unwrap().moments.target() {
            rules.record(&target.game_key);
            listeners |= ngine_core::game::Source::Auto.mask();
        }
        let was_shared = self.share_game;
        self.share_game = sources != 0;
        let league = rules.league();
        self.games
            .lock()
            .unwrap()
            .router
            .configure(rules, Instant::now());
        let events = self.events.clone();
        self.league.update(&self.games, league, move || {
            drop(events.send(Event::GameChanged))
        });
        let events = self.events.clone();
        let err = self.server.update(
            &self.games,
            listeners,
            self.config.gamesense,
            self.state.gg_running,
            move || drop(events.send(Event::GameChanged)),
        );
        self.state.gamesense_error = err;
        let mut games = self.games.lock().unwrap();
        games
            .router
            .foreground(self.state.game.as_deref(), Instant::now());
        if was_shared && !self.share_game {
            ngine_core::game::publish(ngine_core::game::Signal::Offline, Duration::ZERO);
            ngine_core::game::publish_live(&Default::default(), 0, Instant::now());
        }
        drop(games);
        self.publish_game();
    }

    fn publish_game(&mut self) {
        use ngine_core::game::{Signal, publish, publish_live};
        if !self.share_game {
            self.game_frame_at = None;
            return;
        }
        let mut games = self.games.lock().unwrap();
        let now = Instant::now();
        // A GameSense blink is a client-side animation. Keep the shared
        // picture moving without inventing packets or extending its lease.
        if !games.has_animated_lighting(now) {
            self.game_frame_at = None;
        } else if self.game_frame_at.is_none_or(|at| now >= at) {
            games.refresh_lighting(now);
            self.game_frame_at = Some(now + Duration::from_millis(33));
        }
        publish_live(&games.router, self.server.failures, now);
        let ttl = Duration::from_secs(4);
        if let Some((level, left)) = games.router.level(now) {
            publish(Signal::Level(level), left.min(ttl));
        } else if self.server.failures != 0 {
            publish(Signal::Blocked, ttl);
        } else {
            publish(Signal::Waiting, ttl);
        }
    }

    /// Gra, Czat i czysty mikrofon jako domyślne urządzenia Windows, dopóki
    /// użytkownik tego chce.
    fn set_defaults(&mut self, config: &Config) {
        let channels = &config.channels;
        let target = |device: &Option<String>| device.clone().or(channels.output.clone());
        let has_cable = channels.game.device.is_some() || channels.chat.device.is_some();
        let wanted = (channels.take_defaults && has_cable)
            .then(|| {
                Some([
                    target(&channels.game.device)?,
                    target(&channels.chat.device)?,
                ])
            })
            .flatten();
        let current = wasapi::default_output;
        Defaults::swap(
            "output",
            &mut self.defaults,
            wanted,
            current,
            &channels.output,
        );

        let mic = &config.mic;
        let cables = cable::find(&self.state.outputs, &self.state.inputs);
        let exit = cables
            .into_iter()
            .find(|cable| mic.take_default && Some(&cable.entrance.id) == mic.output.as_ref())
            .and_then(|cable| cable.exit);
        let wanted = exit.map(|exit| [exit.id.clone(), exit.id]);
        Defaults::swap(
            "input",
            &mut self.default_mic,
            wanted,
            wasapi::default_input,
            &mic.input,
        );
    }

    fn restore_defaults(&mut self) {
        let config = &self.config;
        let output = &config.channels.output;
        Defaults::swap(
            "output",
            &mut self.defaults,
            None,
            wasapi::default_output,
            output,
        );
        Defaults::swap(
            "input",
            &mut self.default_mic,
            None,
            wasapi::default_input,
            &config.mic.input,
        );
    }

    /// Prace okresowe. Zwraca czas do następnej.
    fn tick(&mut self) -> Duration {
        let now = Instant::now();
        if self.sdk_mix.expired(now) {
            self.set_mix(self.config.chatmix(self.hardware_mix));
        }
        if self.save_at.is_some_and(|at| now >= at) {
            self.save_at = None;
            if let Err(error) = self.config.save(&self.path) {
                ngine_core::trace::error("steel settings", format_args!("not saved: {error:#}"));
            }
        }
        if self.mouse_at.is_some_and(|at| now >= at) {
            self.mouse_at = None;
            self.apply_mouse();
        }

        let metered = self.graph.is_some() && now >= self.meters_at;
        if let Some(graph) = &self.graph
            && metered
        {
            self.meters_at = now + METERS;
            self.meters = graph.meters();
        }
        if crate::audio() {
            if metered && !self.panels.is_empty() {
                self.broadcast(Update::Meters(self.meters.clone()));
            }
            if self.viewing && !self.panels.is_empty() {
                self.broadcast(Update::Live(Box::new(self.live())));
                return Duration::from_millis(40);
            }
            return if self.graph.is_some() && !self.panels.is_empty() {
                METERS
            } else {
                SETTLE
            };
        }
        let active = display::Active::new(&self.config, &self.state);
        let before = self.display.requested();
        self.display.inputs(
            self.state.nova.as_ref().is_some_and(|s| s.dial_report),
            self.graph.is_some(),
            self.scene.count_keys,
        );
        let live = self.live();
        let games = self.games.clone();
        let games = games.lock().unwrap();
        let (station, keyboard, pace) =
            self.display
                .refresh(&self.config, active, &live, &games, system::idle());
        drop(games);
        if self.display.requested() != before {
            self.want();
        }
        if let Some(image) = station {
            let _ = self.station.send(station::Command::Screen(image));
        }
        if let Some(image) = keyboard {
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
        if self.graph.is_some() {
            pace.min(METERS)
        } else {
            pace
        }
    }

    /// Włączone słuchawki, obojętnie z której rodziny.
    fn worn(&self) -> Option<Worn> {
        if let Some(nova) = &self.state.nova {
            return nova.connected.then_some(Worn {
                battery: nova.battery_level(),
                charging: nova.charging,
                muted: nova.mic_muted,
            });
        }
        let headset = self.state.headset.as_ref().filter(|h| h.connected)?;
        Some(Worn {
            battery: headset.battery_level(),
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
            spare: nova.and_then(|n| n.spare_level().map(|_| n.spare)),
            mic_muted: (self.software_muted() && self.confirmed_mute())
                || worn.is_some_and(|w| w.muted),
            mic_level: (self.meters.mic_out / 60.0 + 1.0).clamp(0.0, 1.0),
            spectrum: if self.hears {
                spectrum::bands()
            } else {
                Vec::new()
            },
            keys: self.typing.keys.load(Relaxed),
            pace: self.typing.pace.load(Relaxed) as u16,
        }
    }

    /// Myszy, które mają w pamięci ulotnej coś innego, niż powinny.
    fn mouse_changes(&self, config: &Config) -> Vec<(u64, Mouse, Vec<Packet>)> {
        let change = |device: &ConnectedMouse| {
            let mouse = config.mouse_for(&device.instance)?;
            let saved = self.config.mouse_for(&device.instance)?;
            let applied = self.mouse_applied.get(&device.session);
            let packets = temporary_setup(device.pid, mouse, saved, applied)?;
            Some((device.session, mouse.clone(), packets))
        };
        self.state.mice.iter().filter_map(change).collect()
    }

    fn apply_mouse(&mut self) {
        for (session, mouse, packets) in self.mouse_changes(&self.effective()) {
            if self
                .mouse
                .send(mouse::Command::Setup(session, packets, mouse.dpi.clone()))
                .is_ok()
            {
                self.mouse_applied.insert(session, mouse);
            }
        }
    }

    fn publish(&mut self) {
        if self.state.channels != self.sent.channels {
            self.publish_profile();
        }
        self.publish_sound();
        if self.state != self.sent {
            self.sent = self.state.clone();
            self.broadcast(Update::State(Box::new(self.state.clone())));
        }
        // Wyciszenie klawiszem zmienia konfigurację, ale niekoniecznie State.
        let worn = self.worn();
        let mouse = self
            .state
            .mice
            .iter()
            .find(|m| Some(&m.instance) == self.config.mouse_instance.as_ref())
            .filter(|m| {
                steelngine_core::battery_fresh(self.state.mouse_samples.get(&m.session).copied())
            })
            .and_then(|m| m.battery);
        let status = tray::Audio {
            devices: if crate::audio() {
                Vec::new()
            } else {
                wired(&self.state, mouse.is_some())
            },
            headset: self.state.nova.is_some() || self.state.headset.is_some(),
            connected: worn.is_some(),
            battery: worn.and_then(|w| Some((w.battery?, w.charging))),
            mouse,
            audio_enabled: crate::audio() && self.config.audio_enabled,
            muted: crate::audio()
                && self.config.audio_enabled
                && self.config.mic.muted
                && self.confirmed_mute(),
            push_to_talk: crate::audio()
                && self.config.audio_enabled
                && self.config.has_push_to_talk()
                && self.confirmed_mute()
                && !self.talking,
            hardware_muted: worn.is_some_and(|w| w.muted),
        };
        if self.tray_status.as_ref() != Some(&status) {
            self.tray.show(tray::Status::Audio(status.clone()));
            self.tray_status = Some(status);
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
            self.preview_mic(false);
            self.viewing = false;
            self.display.hold(None);
            self.want();
        }
    }

    fn shut_down(mut self) {
        if self.save_at.is_some() {
            let _ = self.config.save(&self.path);
        }
        self.wanted.stop.store(true, Relaxed);
        self.stop_audio();
        self.server = Default::default();
        self.league = Default::default();
        if self.share_game {
            ngine_core::game::publish(ngine_core::game::Signal::Offline, Duration::ZERO);
            ngine_core::game::publish_live(&Default::default(), 0, Instant::now());
        }
        // Światła gasną pierwsze, żeby nie nadpisały powrotu do pamięci.
        let _ = self.lights.send(lights::Command::Quit);
        if let Some(thread) = self.lights_thread.take() {
            let _ = thread.join();
        }
        let _ = self.station.send(station::Command::Quit);
        let _ = self.keyboard.send(keyboard::Command::Quit);
        let _ = self.mouse.send(mouse::Command::Quit);
        let _ = self.lamp.send(lamp::Command::Quit);
        let _ = self.headset_lamp.send(headset_lamp::Quit);
        let _ = self.headset.send(headset::Command::Quit);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Podłączony sprzęt poza słuchawkami. Mysz z odczytem baterii ma w dymku
/// własny wiersz.
fn wired(state: &State, has_mouse_battery: bool) -> Vec<String> {
    let mice = state.mice.iter().map(|mouse| mouse.pid);
    let mice = mice.filter(|_| !has_mouse_battery);
    let mut names: Vec<_> = state
        .keyboard
        .into_iter()
        .chain(mice)
        .chain(state.lamp)
        .map(|pid| {
            let name = catalog::name(pid);
            name.unwrap_or(ngine_core::t!("steel.program.device"))
                .to_owned()
        })
        .collect();
    names.dedup();
    names
}

/// Programy, dla których profil gry ma sens.
fn is_user_program(exe: &str) -> bool {
    const OWN: &[&str] = &[
        "nginehub",
        "lifengine",
        "lifengine-engine",
        "logingine",
        "logingine-engine",
        "hyperngine",
        "steelngine",
        "steelngine-engine",
        "audiongine",
        "audiongine-engine",
        "explorer",
        "searchhost",
        "startmenuexperiencehost",
        "shellexperiencehost",
    ];
    !OWN.contains(&program_key(exe).as_str())
}

fn split(present: Present) -> (Option<u16>, Option<String>) {
    present.map_or((None, None), |(pid, instance)| (Some(pid), instance))
}

/// Urządzenie bez zapisu w pamięci wraca po odłączeniu do swoich wartości.
fn forgets_everything(pid: u16) -> bool {
    settings::find(pid).is_some_and(|(_, model)| {
        model.describe(&Reading::default()).storage == Storage::UntilReconnected
    })
}

/// Ostatni znany stały kolor każdego urządzenia. Trafia do pamięci razem
/// z ustawieniami, więc błędu odczytu nie wolno pomylić z czernią.
#[derive(Default)]
struct Stills(BTreeMap<String, Rgb>);

impl Stills {
    fn colour(&mut self, key: &str, look: std::io::Result<Look>) -> Option<Rgb> {
        if let Ok(Look { lighting, .. }) = look {
            let is_off = lighting.effect == Effect::Off;
            let brightness = if is_off { 0.0 } else { lighting.brightness };
            let colour = lighting.color.scale(brightness);
            self.0.insert(key.to_owned(), colour);
        }
        self.0.get(key).copied()
    }
}

/// Ustawienia, które działają tylko do odłączenia urządzenia.
#[derive(Default)]
struct Applied(BTreeMap<String, (Instant, BTreeSet<Setting>)>);

impl Applied {
    fn add(
        &mut self,
        instance: &str,
        written: Vec<Setting>,
        connected: Option<Instant>,
        now: Instant,
    ) {
        let mut all: BTreeSet<_> = self.since(instance, connected).into_iter().collect();
        all.extend(written);
        self.0.insert(instance.to_owned(), (now, all));
    }

    /// Co dostał egzemplarz podłączony od tej chwili bez przerwy.
    fn since(&self, instance: &str, connected: Option<Instant>) -> Vec<Setting> {
        let known = self.0.get(instance).zip(connected);
        let valid = known.filter(|((at, _), connected)| at >= connected);
        valid.map_or_else(Vec::new, |((_, settings), _)| {
            settings.iter().copied().collect()
        })
    }

    fn forget(&mut self, instance: Option<&str>) {
        if let Some(instance) = instance {
            self.0.remove(instance);
        }
    }
}

pub(super) fn scene(config: &Config, state: &State) -> Scene {
    let light = |pid: u16, instance: Option<&str>, session, game: Option<&Lighting>| {
        let (element, shape) = catalog::lights(pid)?;
        Some(Light {
            element,
            pid,
            instance: instance.unwrap_or_default().to_owned(),
            session,
            shape,
            zone_keys: keyboards::find(pid).map_or_else(Vec::new, |model| model.zone_keys()),
            known: config.trust_models || catalog::is_verified(pid),
            game: game.cloned(),
            look: Look::default(),
        })
    };
    let game = config.game_lighting(state.game.as_deref());
    let keyboard = state
        .keyboard
        .and_then(|pid| light(pid, state.keyboard_id.as_deref(), 0, game));
    let mice = state.mice.iter().filter_map(|device| {
        let settings = config.mouse_for(&device.instance)?;
        let own = settings.model == mice::family(device.pid);
        own.then(|| light(device.pid, Some(&device.instance), device.session, None))?
    });
    let pad = state
        .lamp
        .and_then(|pid| light(pid, state.lamp_id.as_deref(), 0, None));
    let lights: Vec<_> = keyboard.into_iter().chain(mice).chain(pad).collect();
    Scene {
        sleep: if lights.is_empty() {
            0
        } else {
            config.lights_sleep
        },
        lights,
        count_keys: display::needs(config, state).keys,
    }
}

/// Wątek, który trzyma uchwyt urządzenia.
#[derive(Debug, PartialEq)]
enum Owner {
    Station,
    Headset,
    Keyboard,
    Mouse,
    Pad,
    /// Urządzenie bez świateł i ekranu otwieramy tylko na czas rozmowy.
    None,
}

impl Owner {
    fn of(pid: u16) -> Self {
        if nova::find(pid).is_some() {
            Self::Station
        } else if headsets::find(pid).is_some() {
            Self::Headset
        } else if keyboards::find(pid).is_some() {
            Self::Keyboard
        } else if mice::find(pid).is_some() {
            Self::Mouse
        } else if lamps::find(pid).is_some() {
            Self::Pad
        } else {
            Self::None
        }
    }
}

/// Co wysłać myszy bez trwałego zapisu. Mysz zapisana z panelu dostaje tylko
/// czułość na czas gry, a potem swoją zapisaną. Profil ze starszego pliku
/// idzie w całości, bo mysz go nie pamięta.
fn temporary_setup(
    pid: u16,
    wanted: &Mouse,
    saved: &Mouse,
    applied: Option<&Mouse>,
) -> Option<Vec<Packet>> {
    let profile = mice::find(pid).filter(|_| wanted.model == mice::family(pid))?;
    if wanted.needs_reminding() {
        let current = applied == Some(wanted);
        return (!current).then(|| profile.setup(wanted));
    }
    let now = applied.map_or(&saved.dpi, |mouse| &mouse.dpi);
    (wanted.dpi_saved && *now != wanted.dpi).then(|| profile.dpi_packets(&wanted.dpi))
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::config::GameProfile;

    #[test]
    fn idle_update_is_atomic_and_does_not_replace_other_engine_settings() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.json");
        let mut config = Config::default();
        config.channels.balance = 12;
        config.lights_sleep = 3;
        assert_eq!(
            store_idle(&mut config, &file, 2, 4),
            Err(Error::ChangedMeanwhile)
        );
        assert_eq!(
            store_idle(&mut config, &file, 3, 61),
            Err(Error::UnexpectedReply)
        );
        assert!(!file.exists());
        assert_eq!(
            store_idle(&mut config, &dir.path().join("missing/test.json"), 3, 30),
            Err(Error::NotConfirmed)
        );
        assert_eq!(config.lights_sleep, 3);
        store_idle(&mut config, &file, 3, 60).unwrap();
        let saved = Config::load(&file).unwrap();
        assert_eq!(saved.lights_sleep, 60);
        assert_eq!(saved.channels.balance, 12);
        store_idle(&mut config, &file, 60, 0).unwrap();
        assert_eq!(config.lights_sleep, 0);
    }

    #[test]
    fn multimedia_role_follows_only_when_requested_and_preserves_mix() {
        let mut c = Config::default();
        c.channels.output = Some("headset".into());
        c.channels.balance = -41;
        let mut devices = vec![Device {
            id: "speakers".into(),
            name: "USB".into(),
            is_virtual: false,
            driver_effects: false,
        }];
        assert!(!follow_default(&mut c, &devices, "speakers".into()));
        c.channels.follow_default = true;
        assert!(!follow_default(&mut c, &devices, "missing".into()));
        devices[0].is_virtual = true;
        assert!(!follow_default(&mut c, &devices, "speakers".into()));
        devices[0].is_virtual = false;
        assert!(follow_default(&mut c, &devices, "speakers".into()));
        assert_eq!(c.channels.output.as_deref(), Some("speakers"));
        assert_eq!(c.channels.balance, -41);
    }

    #[test]
    fn disabling_audio_respects_manual_windows_changes_and_each_default_role() {
        let defaults = Defaults {
            previous: ["speakers", "hdmi", "headset"].map(|id| Some(id.to_owned())),
            ours: ["game", "game", "chat"].map(str::to_owned),
        };
        let restore = |index, id| defaults.restore_target(index, id, &None).map(str::to_owned);
        assert_eq!(restore(0, Some("game")).as_deref(), Some("speakers"));
        assert_eq!(restore(1, Some("game")).as_deref(), Some("hdmi"));
        assert_eq!(restore(2, Some("chat")).as_deref(), Some("headset"));
        assert_eq!(restore(2, Some("bluetooth")), None);
        assert_eq!(restore(0, None), None);
    }

    #[test]
    fn a_failed_journal_never_prevents_mute_and_readback_is_required() {
        let mut calls = 0;
        assert!(acquire_mute(
            Some(false),
            |_| Err(std::io::ErrorKind::PermissionDenied.into()),
            || {
                calls += 1;
                true
            },
            || true
        ));
        assert_eq!(calls, 1);
        let mut records = Vec::new();
        assert!(!acquire_mute(
            Some(false),
            |v| {
                records.push(v);
                Ok(())
            },
            || true,
            || false
        ));
        assert_eq!(records, [true, false]);
        assert!(acquire_mute(None, |_| panic!(), || true, || true));
        assert!(acquire_mute(
            Some(true),
            |_| panic!(),
            || panic!(),
            || panic!()
        ));
    }

    #[test]
    fn only_a_previously_open_microphone_may_be_unmuted() {
        let restore = |before| MutedDevice::new("mic".into(), before).restore_unmuted;
        assert!(restore(Ok(false)));
        assert!(!restore(Ok(true)));
        assert!(!restore(Err(anyhow::anyhow!("odłączony"))));
    }

    #[test]
    fn a_manual_unmute_relinquishes_ownership_even_if_the_user_mutes_again() {
        let mut mic = MutedDevice::new("mic".into(), Ok(false));
        assert!(!mic.observe(None));
        assert!(!mic.observe(Some(true)));
        assert!(mic.observe(Some(false)));
        assert!(!mic.observe(Some(true)));
        assert!(!mic.restore_unmuted);
        assert!(!MutedDevice::new("mic".into(), Ok(true)).observe(Some(false)));
    }

    #[test]
    fn endpoint_confirmation_tracks_disconnect_and_external_unmute_without_ownership() {
        for before in [true, false] {
            let mut mic = MutedDevice::new("mic".into(), Ok(before));
            assert!(mic.confirmed);
            assert!(!mic.observe(None));
            assert!(!mic.confirmed);
            assert_eq!(mic.restore_unmuted, !before);
            assert!(!mic.observe(Some(true)));
            assert!(mic.confirmed);
            assert_eq!(mic.observe(Some(false)), !before);
            assert!(!mic.confirmed);
            assert!(!mic.restore_unmuted);
            assert!(!mic.observe(Some(true)));
            assert!(mic.confirmed);
            assert!(!mic.restore_unmuted);
        }
    }

    #[test]
    fn a_saved_mouse_gets_only_the_sensitivity_of_a_game() {
        let pid = mice::RIVAL_5;
        let saved = Mouse {
            dpi_saved: true,
            dpi: vec![800],
            ..Default::default()
        };
        let game = Mouse {
            dpi: vec![400],
            ..saved.clone()
        };
        let packets = |wanted, applied| temporary_setup(pid, wanted, &saved, applied);
        assert!(
            packets(&saved, None).is_none(),
            "zapisanej nie przypominamy"
        );
        let start = packets(&game, None).unwrap();
        assert_eq!((start.len(), start[0].bytes[0]), (1, 0x2d));
        assert!(packets(&game, Some(&game)).is_none());
        assert_eq!(packets(&saved, Some(&game)).unwrap().len(), 1);
    }

    #[test]
    fn only_a_mouse_from_an_old_file_is_set_up_after_connecting() {
        let mut mouse = Mouse::default();
        let packets = |mouse: &Mouse| temporary_setup(mice::RIVAL_5, mouse, mouse, None);
        assert!(packets(&mouse).is_none());
        mouse.managed = true;
        assert_eq!(packets(&mouse).unwrap().len(), 3);
        assert!(temporary_setup(mice::RIVAL_5, &mouse, &mouse, Some(&mouse)).is_none());
        mouse.managed = false;
        mouse.dpi_saved = true;
        assert!(packets(&mouse).is_none());
    }

    #[test]
    fn each_device_with_lights_or_a_screen_has_one_owner() {
        for (pid, owner) in [
            (nova::WIRELESS, Owner::Station),
            (0x1250, Owner::Headset),
            (keyboards::APEX_7_TKL, Owner::Keyboard),
            (mice::RIVAL_5, Owner::Mouse),
            (0x150a, Owner::Pad),
            (0x1b04, Owner::None),
        ] {
            assert_eq!(Owner::of(pid), owner);
            assert!(settings::find(pid).is_some());
        }
    }

    #[test]
    fn disconnected_devices_do_not_drive_rgb_animation_or_input_polling() {
        let mut config = Config {
            lights_sleep: 3,
            ..Default::default()
        };
        let disconnected = scene(&config, &State::default());
        assert!(disconnected.lights.is_empty());
        assert_eq!(disconnected.sleep, 0);
        config.profiles.push(GameProfile {
            exe: "game.exe".into(),
            on: true,
            lighting: Some(Lighting::default()),
            ..Default::default()
        });
        let mut state = State {
            keyboard: Some(keyboards::APEX_7_TKL),
            keyboard_id: Some("board".into()),
            ..Default::default()
        };
        let connected = scene(&config, &state);
        assert_eq!((connected.lights.len(), connected.sleep), (1, 3));
        assert_eq!(connected.lights[0].instance, "board");
        assert!(connected.lights[0].game.is_none());
        state.game = Some("GAME.exe".into());
        assert!(scene(&config, &state).lights[0].game.is_some());
        // Klawiatura bez sterowanych diod nie potrzebuje klatek.
        state.keyboard = Some(0x160e);
        assert!(scene(&config, &state).lights.is_empty());
    }

    #[test]
    fn an_unreadable_file_never_turns_the_saved_colour_black() {
        let broken = || Err(std::io::ErrorKind::PermissionDenied.into());
        let look = |effect| {
            let mut look = Look::default();
            look.lighting.effect = effect;
            look.lighting.color = Rgb(10, 20, 30);
            look.lighting.brightness = 1.0;
            Ok(look)
        };
        let mut stills = Stills::default();
        assert_eq!(stills.colour("a", broken()), None);
        let known = Some(Rgb(10, 20, 30));
        assert_eq!(stills.colour("a", look(Effect::Wave)), known);
        assert_eq!(stills.colour("a", broken()), known);
        assert_eq!(stills.colour("b", broken()), None);
        // Czerń wybrana przez użytkownika nadal jest czernią.
        assert_eq!(stills.colour("a", look(Effect::Off)), Some(Rgb::default()));
    }

    #[test]
    fn temporary_settings_are_forgotten_after_reconnecting() {
        assert!(forgets_everything(0x1628));
        assert!(!forgets_everything(keyboards::APEX_7_TKL));
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut applied = Applied::default();
        let first = || vec![Setting::ActuationPoint];
        assert!(applied.since("a", Some(start)).is_empty());
        applied.add("a", first(), Some(start), at(1));
        applied.add("a", vec![Setting::RapidTrigger], Some(start), at(2));
        assert_eq!(applied.since("a", Some(start)).len(), 2);
        assert!(applied.since("b", Some(start)).is_empty());
        assert!(applied.since("a", None).is_empty());
        // Podłączona od nowa: wcześniejsze wartości przepadły.
        assert!(applied.since("a", Some(at(5))).is_empty());
        applied.add("a", first(), Some(at(5)), at(6));
        assert_eq!(applied.since("a", Some(at(5))), first());
    }
}
