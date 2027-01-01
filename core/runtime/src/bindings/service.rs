//! Jedna kolejka wyjściowa dla wszystkich podłączonych urządzeń.
//! Callback Windows wybiera tylko jawnie skonfigurowane źródła. Nie wykonuje
//! odtwarzania, odczytów dysku ani operacji na uchwytach procesu.
use super::Status;
use super::playback::{Player, Source};
use super::{Action, Chord, Deck, Device, PAUSE_KEY, mouse_key, store, windows};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

mod axes;
#[cfg(test)]
mod tests;
mod worker;

#[derive(Clone, Copy)]
enum Event {
    Reset(usize),
    Input(Source, usize, Action, bool),
    Tap(Source, Chord),
    FocusChanged,
    End,
}

struct Stroke {
    key: u16,
    x: i32,
    y: i32,
    _motion: windows::Motion,
}

struct Slot {
    selected: usize,
    latched: bool,
    stroke: Option<Stroke>,
    /// Zapamiętujemy akcję tylko do puszczenia skonfigurowanego przycisku.
    /// Zwolnienie warstwy nie zmienia klawisza, który trzeba puścić.
    pressed: [Option<Action>; 258],
}

impl Slot {
    fn new(selected: usize) -> Self {
        Self {
            selected,
            latched: false,
            stroke: None,
            pressed: [None; 258],
        }
    }

    fn input(&mut self, deck: &Deck, key: u16, down: bool) -> Option<Action> {
        if !down {
            return self.pressed[key as usize].take();
        }
        let profile = &deck.profiles[self.selected];
        let shifted = self.latched || self.pressed.contains(&Some(Action::Layer));
        let find = |layer| {
            profile
                .bindings
                .iter()
                .find(|b| b.source == key && b.shifted == layer)
                .map(|b| b.action)
        };
        let action = find(shifted).or_else(|| find(false))?;
        if action == Action::ToggleLayer {
            self.latched = !self.latched;
        }
        self.pressed[key as usize] = Some(action);
        Some(action)
    }

    fn cycle(&mut self, deck: &Deck, next: bool) {
        let n = deck.profiles.len();
        self.selected = (self.selected + if next { 1 } else { n - 1 }) % n;
        self.silence_held();
    }

    fn silence_held(&mut self) {
        self.latched = false;
        self.stroke = None;
        // Akcje zostały zwolnione przez Reset. Do fizycznego puszczenia
        // pomijamy powtórki, również przy zmianie profilu przyciskiem.
        for value in self.pressed.iter_mut().flatten() {
            *value = Action::Disabled;
        }
    }
}

type Connected = Arc<Vec<(Device, Deck)>>;
// Brak celu oznacza własne okno edytora lub chwilowy brak aktywnej aplikacji.
type Focus = Option<(usize, u32)>;

struct State {
    slots: Vec<Slot>,
    focus: Focus,
}

struct Router {
    targets: Connected,
    // Stały koszt odrzucenia przycisku, który nie występuje w żadnym profilu.
    configured: Vec<[bool; 258]>,
    state: Mutex<State>,
    tx: SyncSender<Event>,
    stale: AtomicBool,
    stopped: AtomicBool,
    failed: AtomicBool,
}

impl Router {
    fn new(targets: Connected, tx: SyncSender<Event>) -> Self {
        let slots = targets.iter().map(|(_, p)| Slot::new(p.selected)).collect();
        let configured = targets
            .iter()
            .map(|(_, deck)| {
                let mut keys = [false; 258];
                for profile in &deck.profiles {
                    for binding in &profile.bindings {
                        keys[binding.source as usize] = true;
                    }
                }
                keys
            })
            .collect();
        Self {
            targets,
            configured,
            state: Mutex::new(State { slots, focus: None }),
            tx,
            stale: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        }
    }

    fn pause(&self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.tx.try_send(Event::End);
    }

    fn fail(&self) {
        self.failed.store(true, Ordering::Release);
        self.pause();
    }

    fn needs_hook(&self, mouse: bool) -> bool {
        self.targets.iter().enumerate().any(|(i, (device, deck))| {
            device.mouse == mouse
                && deck.replace
                && self.configured[i]
                    .iter()
                    .enumerate()
                    .any(|(vk, enabled)| *enabled && mouse_key(vk as u16) == mouse)
        })
    }

    fn needs_raw(&self, mouse: bool) -> bool {
        self.targets.iter().enumerate().any(|(i, (device, deck))| {
            if mouse == device.mouse {
                return !deck.replace
                    || (mouse
                        && deck.profiles.iter().any(|p| {
                            p.bindings
                                .iter()
                                .any(|b| matches!(b.action, Action::Gesture(_)))
                        }));
            }
            !mouse
                && self.configured[i]
                    .iter()
                    .enumerate()
                    .any(|(vk, enabled)| *enabled && !mouse_key(vk as u16))
        })
    }

    fn target(&self, instance: Option<&str>, key: u16) -> Option<usize> {
        let mouse = mouse_key(key);
        let mut side_panel = None;
        for (i, (device, deck)) in self.targets.iter().enumerate() {
            if !self.configured[i][key as usize] {
                continue;
            }
            if device.mouse != mouse {
                // Nawet w trybie zastępowania przycisków myszy nie przechwytuj
                // klawiszy zwykłej klawiatury. Hook nie zna identyfikatora USB.
                if device.mouse && instance == Some(device.instance.as_str()) {
                    side_panel = Some(i);
                }
            } else if deck.replace {
                // Jedno naciśnięcie nie może wywołać dwóch przypisań.
                return instance.is_none().then_some(i);
            } else if instance == Some(device.instance.as_str()) {
                return Some(i);
            }
        }
        side_panel
    }

    fn route(&self, instance: Option<&str>, key: u16, down: bool) -> bool {
        if key == PAUSE_KEY && down {
            self.pause();
        }
        if self.stopped.load(Ordering::Acquire) || !super::valid_output(key) {
            return false;
        }
        let Some(i) = self.target(instance, key) else {
            return false;
        };
        self.dispatch(i, key, down, windows::foreground())
    }

    fn raw(&self, instance: &str, event: windows::Event) {
        match event {
            windows::Event::Motion(dx, dy) => {
                if self.stale.load(Ordering::Acquire) || self.stopped.load(Ordering::Acquire) {
                    return;
                }
                let mut state = self.state.lock().unwrap();
                for (slot, (device, _)) in state.slots.iter_mut().zip(self.targets.iter()) {
                    if let Some(stroke) = &mut slot.stroke
                        && device.instance == instance
                    {
                        stroke.x = stroke.x.saturating_add(dx);
                        stroke.y = stroke.y.saturating_add(dy);
                    }
                }
            }
            windows::Event::Removed => {
                let mut state = self.state.lock().unwrap();
                for (i, (device, _)) in self.targets.iter().enumerate() {
                    if device.instance == instance {
                        // The original button may never emit KeyUp. Keep the
                        // current profile but release all state for this unit.
                        state.slots[i] = Slot::new(state.slots[i].selected);
                        self.enqueue(Event::Reset(i));
                    }
                }
            }
            _ => {
                event.dispatch(&mut |key, down| self.route(Some(instance), key, down));
            }
        }
    }

    fn enqueue(&self, event: Event) -> bool {
        if self.tx.try_send(event).is_ok() {
            return true;
        }
        // Przy przepełnieniu nie wolno zgubić pojedynczego KeyUp.
        self.fail();
        false
    }

    fn dispatch(&self, index: usize, key: u16, down: bool, focus: Focus) -> bool {
        let mut state = self.state.lock().unwrap();
        if self.stopped.load(Ordering::Acquire) {
            return false;
        }
        if state.focus != focus && !self.stale.swap(true, Ordering::AcqRel) {
            self.enqueue(Event::FocusChanged);
        }
        let slot = &mut state.slots[index];
        // Przy zmianie aplikacji nie przechwytuj oryginału dla starego profilu.
        // Puszczenie w edytorze nadal kończy poprzednie fizyczne naciśnięcie.
        if focus.is_none() || self.stale.load(Ordering::Acquire) {
            if !down {
                slot.pressed[key as usize] = None;
            }
            return false;
        }
        if down && slot.pressed[key as usize].is_some() {
            return true;
        }
        let deck = &self.targets[index].1;
        let Some(action) = slot.input(deck, key, down) else {
            return false;
        };
        let source = Source { device: index, key };
        if let Action::Gesture(gesture) = action {
            if down {
                // Two competing gestures on one mouse have no clear owner.
                if slot.stroke.take().is_none() {
                    slot.stroke = Some(Stroke {
                        key,
                        x: 0,
                        y: 0,
                        _motion: windows::Motion::start(),
                    });
                }
            } else if let Some(stroke) = slot.stroke.take_if(|s| s.key == key)
                && let Some(chord) = gesture.resolve(stroke.x, stroke.y)
            {
                return self.enqueue(Event::Tap(source, chord));
            }
            return true;
        }
        if down && matches!(action, Action::NextProfile | Action::PreviousProfile) {
            slot.cycle(deck, action == Action::NextProfile);
            return self.enqueue(Event::Reset(index));
        }
        self.enqueue(Event::Input(source, slot.selected, action, down))
    }

    fn focus(&self, focus: Focus, exe: &str, inbox: &Receiver<Event>) {
        // Nazwy aplikacji przetwarzamy poza blokadą używaną przez procedurę Windows.
        // Edytor pokazuje ostatni profil zewnętrznego okna. Sam nie wybiera profilu.
        let profiles = self
            .targets
            .iter()
            .map(|(_, deck)| {
                focus?;
                deck.profiles
                    .iter()
                    .any(|profile| !profile.app.is_empty())
                    .then(|| deck.automatic(exe))
            })
            .collect::<Vec<_>>();
        let mut state = self.state.lock().unwrap();
        while inbox.try_recv().is_ok() {}
        for (slot, automatic) in state.slots.iter_mut().zip(profiles) {
            if let Some(selected) = automatic {
                slot.selected = selected;
            }
            slot.silence_held();
        }
        state.focus = focus;
        self.stale.store(false, Ordering::Release);
    }

    fn status(&self, device: &Device) -> Option<Status> {
        // Zatrzymanie dotyczy całej usługi, także egzemplarzy podłączonych po F12.
        if self.failed.load(Ordering::Acquire) {
            return Some(Status::Unavailable);
        }
        if self.stopped.load(Ordering::Acquire) {
            return Some(Status::Paused);
        }
        let index = self.targets.iter().position(|(d, _)| d == device)?;
        Some(Status::Active(
            self.state.lock().unwrap().slots[index].selected,
        ))
    }
}

fn validate(targets: &[(Device, Deck)]) -> io::Result<()> {
    if targets.is_empty()
        || targets.iter().any(|(d, deck)| {
            d.instance.is_empty() || !deck.enabled || deck.validate(d.mouse).is_err()
        })
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if Service::conflicts(targets, false) || Service::conflicts(targets, true) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    Ok(())
}

/// Utrzymuj tak długo, jak wymagają tego aktywne profile w procesie.
pub struct Service {
    router: Arc<Router>,
    axes: Vec<axes::Session>,
    worker: Option<JoinHandle<()>>,
    _owner: Arc<std::fs::File>,
}

impl Service {
    pub fn start(targets: Vec<(Device, Deck)>) -> io::Result<Self> {
        validate(&targets)?;
        // Hub oraz samodzielny panel nie mogą równocześnie wysłać tego samego makra.
        let folder = store::folder()?;
        std::fs::create_dir_all(&folder)?;
        let owner = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join("service.lock"))?;
        owner.try_lock()?;
        let owner = Arc::new(owner);
        let (tx, rx) = sync_channel(256);
        let router = Arc::new(Router::new(Arc::new(targets), tx));
        let mut raw = Vec::new();
        for mouse in [false, true] {
            if router.needs_raw(mouse) {
                let r = router.clone();
                raw.push(windows::Raw::profile(mouse, move |instance, event| {
                    r.raw(instance, event);
                })?);
            }
        }
        let keyboard = router.needs_hook(false);
        let mouse = router.needs_hook(true);
        let global = if keyboard || mouse {
            let r = router.clone();
            Some(windows::Hook::start(keyboard, mouse, move |key, down| {
                r.route(None, key, down)
            })?)
        } else {
            None
        };
        let r = router.clone();
        let worker = thread::Builder::new()
            .name("input-profiles".into())
            .spawn(move || {
                worker::run(&r, rx, keyboard);
                // F12 i błąd transportu również odpinają nasłuch.
                drop((global, raw));
            })?;
        Ok(Self {
            axes: axes::start(&router, &owner),
            router,
            worker: Some(worker),
            _owner: owner,
        })
    }

    pub fn status(&self, device: &Device) -> Option<Status> {
        self.router.status(device)
    }

    pub fn axis_status(&self, device: &Device) -> Option<crate::analog::Status> {
        self.axes
            .iter()
            .find(|session| &session.device == device)?
            .status()
    }

    /// Odświeżenie listy USB nie wznawia usługi zatrzymanej przez użytkownika.
    /// Wznowienie wymaga jawnego zastosowania profilu i utworzenia nowej usługi.
    pub fn matches(&self, devices: &[(Device, Deck)]) -> bool {
        self.router.stopped.load(Ordering::Acquire) || *self.router.targets == devices
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.router.pause();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn play(event: Event, targets: &Connected, player: &mut Player, now: u64) {
    match event {
        Event::Reset(i) => player.reset(i),
        Event::Tap(source, chord) => {
            player.key(source, Action::Key(chord), true);
            player.key(source, Action::Key(chord), false);
        }
        Event::Input(source, profile, action, down) => {
            if down && let Action::Macro(id) = action {
                let macros = &targets[source.device].1.profiles[profile].macros;
                if let Some(m) = macros.iter().find(|m| m.id == id) {
                    player.start(source, m, now);
                }
            } else if down && action == Action::Stop {
                player.stop_macros();
            } else {
                player.key(source, action, down);
            }
        }
        Event::FocusChanged | Event::End => {}
    }
}
