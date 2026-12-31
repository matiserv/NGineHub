//! Myszy: czułość, odświeżanie, przyciski, światła i bateria.

use super::queue::{self, Receiver, Sender, channel};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::mpsc::RecvTimeoutError;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::adapters::usb_instance_for_hid;
use ngine_core::hid::{HidDevice, HidResult};
use ngine_core::layout::Element;
use ngine_core::live::Frame;
use steelngine_core::ConnectedMouse;
use steelngine_core::config::Rgb;
use steelngine_core::mice::{self, Profile};
use steelngine_core::packet::Packet;

use super::{Found, GAP, Line, Question, RETRY, Shown, fit, found, open_one};
use crate::lights::{RIVAL_5_DESTINY, WIRED_FRAME};

const BATTERY: Duration = Duration::from_secs(60);

pub enum Command {
    /// Ustawienia do pamięci ulotnej: czułość na czas gry albo profil
    /// ze starszego pliku. Nigdy nie zapisują się na stałe.
    Setup(u64, Vec<Packet>, Vec<u16>),
    Colors(u64, Vec<Rgb>),
    Release(u64),
    Ask(Question),
    Quit,
}

impl queue::Command for Command {
    fn supersedes(&self, old: &Self) -> bool {
        match (self, old) {
            (Self::Colors(to, _) | Self::Release(to), Self::Colors(from, _)) => to == from,
            (Self::Quit, Self::Colors(..)) => true,
            _ => false,
        }
    }
}

#[derive(Debug)]
pub enum Event {
    Present(Vec<ConnectedMouse>),
    Battery(u64, Option<(u8, bool)>),
    Awake(u64),
    /// The complete volatile setup was sent to this USB session.
    Applied(u64, Vec<u16>),
}

/// Wybieramy najlepszą kolekcję oddzielnie dla każdego fizycznego USB.
/// Brak powiązania oznacza brak sterowania, nigdy pierwszą mysz o tym PID.
fn collections(
    entries: &[Found],
    identify: impl Fn(&str) -> Option<String>,
) -> BTreeMap<String, &Found> {
    let mut best = BTreeMap::new();
    for entry in entries {
        let Some(profile) = mice::find(entry.pid) else {
            continue;
        };
        let Some(rank) = fit(entry, profile.interface, 0xffc0) else {
            continue;
        };
        let Some(id) = entry.path.to_str().ok().and_then(&identify) else {
            continue;
        };
        let candidate = (rank, &entry.path, entry);
        let current = best.entry(id).or_insert(candidate);
        if (rank, &entry.path) < (current.0, current.1) {
            *current = candidate;
        }
    }
    best.into_iter()
        .map(|(id, (_, _, entry))| (id, entry))
        .collect()
}

#[derive(Default)]
struct Pending {
    setup: Option<(Vec<Packet>, Vec<u16>)>,
    colors: Option<Vec<Rgb>>,
    release: bool,
}

impl Pending {
    /// Przed pierwszym pakietem koloru czekamy w kolejce, żeby w tym
    /// czasie móc obsłużyć inną mysz lub zastąpić klatkę nowszą.
    fn colors_at(&self, frame: Instant, packet: Instant) -> Option<Instant> {
        self.colors.as_ref().map(|_| frame.max(packet))
    }

    fn take_colors(&mut self, now: Instant, frame: Instant, packet: Instant) -> Option<Vec<Rgb>> {
        if now < self.colors_at(frame, packet)? {
            return None;
        }
        self.colors.take()
    }

    fn accept(&mut self, session: u64, command: Command) {
        match command {
            Command::Setup(to, packets, dpi) if session == to => self.setup = Some((packets, dpi)),
            Command::Colors(to, colors) if session == to => self.colors = Some(colors),
            Command::Release(to) if session == to => {
                self.colors = None;
                self.release = true;
            }
            _ => {}
        }
    }
}

struct Connection {
    mouse: ConnectedMouse,
    path: CString,
    device: HidDevice,
    profile: &'static Profile,
    next_packet: Instant,
    battery_at: Option<Instant>,
    shown: Shown,
    /// W pamięci ulotnej mogła zostać ostatnia klatka animacji.
    repainted: bool,
    pending: Pending,
}

impl Connection {
    fn open(instance: &str, entry: &Found, session: u64) -> Option<Self> {
        let profile = mice::find(entry.pid)?;
        let device = open_one(entry, instance)?;
        Some(Self {
            mouse: ConnectedMouse {
                instance: instance.to_owned(),
                pid: entry.pid,
                session,
                battery: None,
            },
            path: entry.path.clone(),
            device,
            profile,
            next_packet: Instant::now(),
            battery_at: profile.battery_query().map(|_| Instant::now()),
            shown: {
                let mut shown = Shown::new(Element::Mouse, Some(instance));
                if matches!(entry.pid, mice::RIVAL_5 | RIVAL_5_DESTINY) {
                    shown.minimum = WIRED_FRAME;
                }
                shown
            },
            repainted: false,
            pending: Pending::default(),
        })
    }

    /// Zapis utrwala także światła, więc klatkę animacji zastępuje na ten czas
    /// stały kolor.
    fn answer(&mut self, question: Question) -> HidResult<()> {
        let mut line = line_to(&self.device, &self.mouse, self.next_packet);
        let repaint = self.repainted && question.writes();
        let packets = repaint.then(|| {
            if ngine_core::openrgb::external_active() {
                return Vec::new();
            }
            let still = question.still.map(|rgb| self.shown.order().base.color(rgb));
            resting(self.profile, still)
        });
        question.answer_resting(&mut line, packets);
        if repaint && !ngine_core::openrgb::external_active() {
            self.shown
                .replay(|frame| line.send_colors(&self.profile.colors(&frame.zones, None)))?;
        }
        self.next_packet = line.ready;
        Ok(())
    }

    fn flush(&mut self, emit: &impl Fn(Event)) -> HidResult<()> {
        let mut line = line_to(&self.device, &self.mouse, self.next_packet);
        if let Some((packets, dpi)) = self.pending.setup.take()
            && !packets.is_empty()
        {
            line.send_all(&packets)?;
            emit(Event::Applied(self.mouse.session, dpi));
        }
        // Ustawienia mogły przesunąć termin następnego pakietu.
        let mut colors = self
            .pending
            .take_colors(Instant::now(), self.shown.ready, line.ready);
        if colors.is_some() && ngine_core::openrgb::external_active() {
            colors = None;
            self.shown.clear();
        }
        if std::mem::take(&mut self.pending.release) {
            self.shown.clear();
        }
        if let Some(colors) = colors
            && colors.len() == self.profile.zones.len()
        {
            self.shown.send(
                Frame {
                    zones: colors,
                    ..Default::default()
                },
                |frame, before| {
                    if before.is_none() {
                        line.send_all(&self.profile.steady())?;
                    }
                    let before = before.map(|previous| previous.zones.as_slice());
                    line.send_colors(&self.profile.colors(&frame.zones, before))
                },
            )?;
            self.repainted = true;
        }
        if self.battery_at.is_some_and(|at| Instant::now() >= at) {
            let battery = read_battery(&mut line, self.profile)?;
            if battery.is_some() || self.mouse.battery.is_some() {
                if self.mouse.battery.is_none() {
                    self.shown.clear();
                    emit(Event::Awake(self.mouse.session));
                }
                self.mouse.battery = battery;
                emit(Event::Battery(self.mouse.session, battery));
            }
            let wait = if battery.is_some() {
                BATTERY
            } else {
                BATTERY / 6
            };
            self.battery_at = Some(Instant::now() + wait);
        }
        self.next_packet = line.ready;
        Ok(())
    }
}

/// Światła, które mogą trafić do pamięci razem z ustawieniami.
fn resting(profile: &Profile, still: Option<Rgb>) -> Vec<Packet> {
    still.map_or_else(Vec::new, |color| {
        profile.colors(&vec![color; profile.zones.len()], None)
    })
}

fn line_to<'a>(device: &'a HidDevice, mouse: &ConnectedMouse, ready: Instant) -> Line<'a> {
    let gap = if mouse.pid == mice::RIVAL_5 {
        Duration::ZERO
    } else {
        GAP
    };
    let mut line = Line::new(device, gap);
    line.ready = ready;
    line
}

pub fn spawn(emit: impl Fn(Event) + Send + 'static) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || run(rx, emit));
    (tx, thread)
}

fn run(rx: Receiver<Command>, emit: impl Fn(Event)) {
    let mut connected = BTreeMap::<String, Connection>::new();
    let mut session = 0u64;
    let mut scan_at = Instant::now();
    loop {
        let mut changed = false;
        if Instant::now() >= scan_at {
            let entries = found();
            let candidates = collections(&entries, usb_instance_for_hid);
            connected.retain(|id, current| {
                let keep = candidates.get(id).is_some_and(|entry| {
                    current.path == entry.path && current.mouse.pid == entry.pid
                });
                changed |= !keep;
                keep
            });
            for (id, entry) in candidates {
                if let std::collections::btree_map::Entry::Vacant(slot) = connected.entry(id) {
                    session += 1;
                    if let Some(device) = Connection::open(slot.key(), entry, session) {
                        slot.insert(device);
                        changed = true;
                    }
                }
            }
            scan_at = Instant::now() + RETRY;
        }
        if changed {
            publish(&connected, &emit);
        }

        let wake_at = connected
            .values()
            .filter_map(|c| c.pending.colors_at(c.shown.ready, c.next_packet))
            .fold(scan_at, Instant::min);
        let first = rx.recv_timeout(wake_at.saturating_duration_since(Instant::now()));
        if matches!(first, Err(RecvTimeoutError::Disconnected)) {
            return;
        }
        let count = connected.len();
        match first {
            Ok(Command::Quit) => return,
            Ok(Command::Ask(question)) => {
                // Inne egzemplarze i urządzenia tuż po podłączeniu.
                let id = question.request.instance.clone();
                if let Some(current) = connected.get_mut(&id) {
                    if current.answer(question).is_err() {
                        connected.remove(&id);
                    }
                } else {
                    question.answer_alone();
                }
            }
            Ok(
                command @ (Command::Setup(target, ..)
                | Command::Colors(target, _)
                | Command::Release(target)),
            ) => {
                if let Some(current) = connected.values_mut().find(|c| c.mouse.session == target) {
                    if current.pending.colors.is_some() && !matches!(command, Command::Setup(..)) {
                        current.shown.skipped();
                    }
                    current.pending.accept(target, command);
                }
            }
            Err(_) => {}
        }
        connected.retain(|_, current| current.flush(&emit).is_ok());
        if connected.len() != count {
            publish(&connected, &emit);
        }
    }
}

fn publish(connected: &BTreeMap<String, Connection>, emit: &impl Fn(Event)) {
    let mut list: Vec<_> = connected.values().map(|c| c.mouse.clone()).collect();
    list.sort_by_key(|mouse| mouse.pid);
    emit(Event::Present(list));
}

fn read_battery(line: &mut Line, profile: &Profile) -> HidResult<Option<(u8, bool)>> {
    let Some(query) = profile.battery_query() else {
        return Ok(None);
    };
    let mut reply = [0; 64];
    for _ in 0..super::MAX_DRAIN {
        if line.device.read_timeout(&mut reply, 0)? == 0 {
            break;
        }
    }
    // Odpowiedź odczytujemy sami.
    line.send(&Packet {
        reply: false,
        ..query
    })?;
    let read = line.device.read_timeout(&mut reply, 200)?;
    Ok(profile.battery(&reply[..read]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_wait_for_both_deadlines_and_only_the_latest_survives() {
        let start = Instant::now();
        let frame = start + WIRED_FRAME;
        let packet = start + GAP;
        let mut pending = Pending::default();
        assert_eq!(pending.colors_at(frame, packet), None);
        pending.accept(1, Command::Colors(1, vec![Rgb(1, 2, 3)]));
        assert_eq!(pending.colors_at(frame, start), Some(frame));
        assert_eq!(pending.take_colors(start, frame, start), None);

        // Po ustawieniach pakiet może być gotowy później niż klatka.
        assert_eq!(pending.colors_at(frame, packet), Some(packet));
        assert_eq!(pending.take_colors(frame, frame, packet), None);
        pending.accept(1, Command::Colors(1, vec![Rgb(4, 5, 6)]));
        assert_eq!(
            pending.take_colors(packet, frame, packet).unwrap(),
            [Rgb(4, 5, 6)]
        );
        assert_eq!(pending.colors_at(frame, packet), None);

        pending.accept(1, Command::Colors(1, vec![Rgb(7, 8, 9)]));
        pending.accept(1, Command::Release(1));
        assert!(pending.release);
        assert_eq!(pending.take_colors(packet, frame, packet), None);
    }

    #[test]
    fn picks_a_vendor_collection_for_each_instance_and_never_guesses() {
        let interface = mice::find(mice::RIVAL_5).unwrap().interface;
        let entry = |path: &str, page| Found {
            pid: mice::RIVAL_5,
            interface,
            page,
            usage: 1,
            path: CString::new(path).unwrap(),
            name: "Rival 5".to_string(),
        };
        let entries = [
            entry("a-alt", 0xff00),
            entry("b", 0xffc0),
            entry("unknown", 0xffc0),
            entry("a", 0xffc0),
        ];
        let chosen = collections(&entries, |path| match path {
            "a-alt" | "a" => Some("first".into()),
            "b" => Some("second".into()),
            _ => None,
        });
        assert_eq!(chosen.len(), 2);
        assert_eq!(chosen["first"].path.to_str().unwrap(), "a");
        assert_eq!(chosen["second"].path.to_str().unwrap(), "b");
    }

    #[test]
    fn a_save_without_a_known_colour_sends_no_lights() {
        for profile in mice::profiles() {
            assert!(resting(profile, None).is_empty());
        }
        let rival = mice::find(mice::RIVAL_5).unwrap();
        let packets = resting(rival, Some(Rgb(1, 2, 3)));
        assert_eq!(packets[0].bytes[..6], [0x21, 0xff, 0x03, 1, 2, 3]);
    }

    #[test]
    fn replug_rejects_all_commands_of_old_session_even_when_pid_matches() {
        let mut pending = Pending::default();
        pending.accept(2, Command::Setup(1, vec![Packet::default()], vec![400]));
        pending.accept(2, Command::Colors(1, vec![Rgb(1, 2, 3)]));
        pending.accept(2, Command::Release(1));
        assert!(pending.setup.is_none());
        assert!(pending.colors.is_none());
        assert!(!pending.release);
        pending.accept(2, Command::Setup(2, vec![Packet::default()], vec![800]));
        pending.accept(2, Command::Colors(2, vec![Rgb(3, 2, 1)]));
        pending.accept(2, Command::Release(1));
        let (packets, dpi) = pending.setup.unwrap();
        assert_eq!(packets.len(), 1);
        assert_eq!(dpi, [800]);
        assert_eq!(pending.colors.unwrap(), [Rgb(3, 2, 1)]);
    }
}
