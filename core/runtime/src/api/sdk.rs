//! Public v1 contract. The private AudioNGine pipe and driver messages do not
//! cross this boundary. A connection owns all of its leases until EOF or expiry.
use super::*;
use crate::screen::{self, Kind, Layout, Widget};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};

const MAX_LINE: u64 = 32768;
const TTL: Duration = Duration::from_secs(6);
type Outcome = Result<Value, &'static str>;

#[derive(Deserialize)]
struct Hello {
    versions: Vec<u16>,
}
#[derive(Deserialize)]
#[cfg_attr(not(windows), allow(dead_code))]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Ping,
    Batteries,
    GameProfiles,
    Lighting,
    SetLighting {
        effect: Option<String>,
        colour: Option<crate::config::Rgb>,
        brightness: Option<f32>,
        enabled: Option<bool>,
    },
    ReleaseLighting,
    Screens,
    Show {
        screen: String,
        widgets: Vec<Item>,
        brightness: Option<u8>,
        rotation: Option<u16>,
        background: Option<[u8; 3]>,
    },
    Release {
        screen: String,
    },
    Mix,
    Balance {
        value: i16,
    },
    Step {
        delta: i16,
    },
    Center,
    ReleaseMix,
    Close,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    kind: String,
    rect: Option<[u16; 4]>,
    color: Option<[u8; 3]>,
    text: Option<String>,
}
impl Item {
    fn widget(self) -> Result<Widget, &'static str> {
        let kind = match self.kind.as_str() {
            "clock" => Kind::Clock,
            "date" => Kind::Date,
            "text" => Kind::Text,
            "cpu_load" => Kind::CpuLoad,
            "gpu_load" => Kind::GpuLoad,
            "cpu_temp" => Kind::CpuTemp,
            "gpu_temp" => Kind::GpuTemp,
            "ram" => Kind::Ram,
            "fps" => Kind::Fps,
            "rgb" => Kind::Rgb,
            "track" => Kind::Track,
            // A client cannot ask the host to read a local or network file.
            _ => return Err("unsupported_widget"),
        };
        let [x, y, width, height] = self.rect.unwrap_or([0, 0, 1000, 1000]);
        let text = self.text.unwrap_or_default();
        if (!text.is_empty() && kind != Kind::Text)
            || text.len() > 1024
            || x.saturating_add(width) > 1000
            || y.saturating_add(height) > 1000
        {
            return Err("invalid_widget");
        }
        Ok(Widget {
            kind,
            x,
            y,
            width,
            height,
            text,
            color: self.color.unwrap_or([255; 3]),
        })
    }
}
static OWNERS: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());
#[cfg(test)]
pub(super) static TEST_LIGHTING: Mutex<()> = Mutex::new(());
static NEXT: AtomicUsize = AtomicUsize::new(1);

/// Validate again on the UI thread after crossing the work queue.
pub fn owns_lighting(owner: usize) -> bool {
    lock(&OWNERS).get("rgb") == Some(&owner)
        && lock(&LIGHT)
            .as_ref()
            .is_some_and(|(id, active)| *id == owner && !active.load(Ordering::Acquire))
}
static LIGHT: Mutex<Option<(usize, Arc<AtomicBool>)>> = Mutex::new(None);
/// A local user action has priority over the current external client.
pub fn preempt_lighting(owner: usize) {
    if let Some((id, cancelled)) = lock(&LIGHT).as_ref()
        && *id == owner
    {
        cancelled.store(true, Ordering::Release);
    }
}
struct Session<'a> {
    handler: Option<&'a (dyn Fn(Call) -> Result<Value, Refusal> + Send + Sync + 'a)>,
    lighting: bool,
    id: usize,
    access: Access,
    cancelled: Arc<AtomicBool>,
    layouts: BTreeMap<String, Layout>,
    refreshed: Instant,
    mix: bool,
}
fn screen_id(id: &str) -> String {
    format!("screen-{:016x}", crate::chatmix::route_key(id))
}
impl Session<'_> {
    fn new(access: Access) -> Self {
        Self {
            handler: None,
            lighting: false,
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            access,
            cancelled: Arc::default(),
            layouts: BTreeMap::new(),
            refreshed: Instant::now(),
            mix: false,
        }
    }
    fn permitted(&self) -> Result<(), &'static str> {
        if self.cancelled.load(Ordering::Acquire) {
            Err("revoked")
        } else {
            Ok(())
        }
    }
    fn claim(&self, key: &str) -> Result<(), &'static str> {
        self.permitted()?;
        let mut owners = lock(&OWNERS);
        if *owners.entry(key.to_owned()).or_insert(self.id) != self.id {
            return Err("busy");
        }
        Ok(())
    }
    fn release(&self, key: &str) {
        let mut owners = lock(&OWNERS);
        if owners.get(key) == Some(&self.id) {
            owners.remove(key);
        }
    }
    fn check_displays(&mut self, contains: impl Fn(&str) -> bool) -> Result<(), &'static str> {
        let gone: Vec<_> = self
            .layouts
            .keys()
            .filter(|id| !contains(id))
            .cloned()
            .collect();
        if gone.is_empty() {
            return Ok(());
        }
        for id in gone {
            let _ = screen::override_layout(&id, None);
            self.layouts.remove(&id);
            self.release(&screen_id(&id));
        }
        Err("screen_disconnected")
    }
    fn renew(&mut self) -> Result<(), &'static str> {
        #[cfg(windows)]
        if self.mix && self.refreshed.elapsed() >= Duration::from_secs(2) {
            self.permitted()?;
            let _ = crate::chatmix::call(crate::chatmix::Request::Keep {
                owner: self.mix_owner(),
            });
        }
        if !self.layouts.is_empty() {
            let displays = screen::streaming_displays();
            self.check_displays(|id| displays.iter().any(|d| d.0 == id))?;
        }
        if self.refreshed.elapsed() >= Duration::from_secs(2) {
            for id in self.layouts.keys() {
                self.permitted()?;
                screen::renew(id).map_err(|_| "unavailable")?;
            }
            self.refreshed = Instant::now();
        }
        Ok(())
    }
    fn dispatch(&self, call: Call) -> Outcome {
        self.permitted()?;
        let profiles = matches!(call, Call::GameProfiles);
        (self.handler.ok_or("unavailable")?)(call).map_err(|why| match why {
            Refusal::Invalid(_) => "invalid_value",
            Refusal::Busy if profiles => "unavailable",
            Refusal::Busy => "busy",
            Refusal::NotFound => "not_found",
        })
    }
    fn stop_lighting(&mut self) {
        if !self.lighting {
            return;
        }
        self.lighting = false;
        if let Some(handler) = self.handler {
            let _ = handler(Call::SessionLighting {
                owner: self.id,
                change: None,
            });
        }
        *lock(&LIGHT) = None;
        self.release("rgb");
    }
    fn process(&mut self, command: Command) -> Outcome {
        self.permitted()?;
        let renew = self.renew();
        if matches!(command, Command::Show { .. } | Command::Release { .. }) {
            renew?;
        }
        self.permitted()?;
        self.handle(command)
    }

    fn handle(&mut self, command: Command) -> Outcome {
        use Command::*;
        match command {
            Ping | Close => Ok(json!({})),
            Batteries if self.access == Access::Batteries => self.dispatch(Call::Batteries),
            GameProfiles if self.access == Access::GameProfiles => {
                self.dispatch(Call::GameProfiles)
            }
            Lighting if self.access == Access::Lighting => self.dispatch(Call::Rgb),
            ReleaseLighting if self.access == Access::Lighting => {
                self.stop_lighting();
                Ok(json!({}))
            }
            SetLighting {
                effect,
                colour,
                brightness,
                enabled,
            } if self.access == Access::Lighting => {
                let change = RgbChange {
                    effect,
                    colour,
                    brightness,
                    enabled,
                    ..Default::default()
                };
                let already_owned = self.lighting;
                self.claim("rgb")?;
                *lock(&LIGHT) = Some((self.id, self.cancelled.clone()));
                self.lighting = true;
                let answer = self.dispatch(Call::SessionLighting {
                    owner: self.id,
                    change: Some(change),
                });
                if answer.is_err() && !already_owned {
                    self.stop_lighting();
                }
                answer
            }
            Batteries | GameProfiles | Lighting | ReleaseLighting | SetLighting { .. } => {
                Err("forbidden")
            }
            Mix | Balance { .. } | Step { .. } | Center | ReleaseMix => {
                if !self.access.chatmix() {
                    return Err("forbidden");
                }
                self.audio(command)
            }
            _ if !self.access.screens() => Err("forbidden"),
            Screens => {
                let displays:Vec<Value>=screen::streaming_displays().into_iter().map(|(id,name,d)|json!({
                    "id":screen_id(&id),"name":name,"width":d.width,"height":d.height,"round":d.round,
                    "monochrome":d.mono,"busy":lock(&OWNERS).contains_key(&screen_id(&id))
                })).collect();
                Ok(json!({"screens":displays}))
            }
            Release { screen: key } => {
                if let Some(id) = self.layouts.keys().find(|id| screen_id(id) == key).cloned() {
                    screen::override_layout(&id, None).map_err(|_| "unavailable")?;
                    self.layouts.remove(&id);
                    self.release(&key);
                }
                Ok(json!({}))
            }
            Show {
                screen: key,
                widgets,
                brightness,
                rotation,
                background,
            } => {
                let layout = Layout {
                    enabled: true,
                    brightness: brightness.unwrap_or(100),
                    rotation: rotation.unwrap_or(0),
                    background: background.unwrap_or([0; 3]),
                    widgets: widgets
                        .into_iter()
                        .map(Item::widget)
                        .collect::<Result<_, _>>()?,
                    ..Default::default()
                };
                if !layout.valid() {
                    return Err("invalid_layout");
                }
                let mut matching = screen::streaming_displays()
                    .into_iter()
                    .filter(|(id, _, _)| screen_id(id) == key);
                let Some((id, _, _)) = matching.next() else {
                    return Err("missing_screen");
                };
                if matching.next().is_some() {
                    return Err("ambiguous_screen");
                }
                self.claim(&key)?;
                if self.permitted().is_err() {
                    if !self.layouts.contains_key(&id) {
                        self.release(&key);
                    }
                    return Err("revoked");
                }
                if screen::override_layout(&id, Some(&layout)).is_err() {
                    if !self.layouts.contains_key(&id) {
                        self.release(&key);
                    }
                    return Err("unavailable");
                }
                self.layouts.insert(id, layout);
                Ok(json!({"accepted":true}))
            }
        }
    }

    #[cfg(windows)]
    fn mix_owner(&self) -> u64 {
        (u64::from(std::process::id()) << 32) | self.id as u64
    }

    #[cfg(windows)]
    fn audio(&mut self, op: Command) -> Outcome {
        use crate::chatmix::{Request as Input, Source, call};
        if matches!(op, Command::ReleaseMix) {
            self.stop_mix();
            return Ok(json!({}));
        }
        let owner = self.mix_owner();
        let input = match op {
            Command::Balance { value } if (-100..=100).contains(&value) => Input::Temporary {
                owner,
                relative: false,
                value,
            },
            Command::Step { delta } if (-200..=200).contains(&delta) => Input::Temporary {
                owner,
                relative: true,
                value: delta,
            },
            Command::Center => Input::Temporary {
                owner,
                relative: false,
                value: 0,
            },
            Command::Mix => Input::Get {},
            _ => return Err("invalid_value"),
        };
        let summary = |s: crate::chatmix::State| {
            json!({"enabled":s.audio_enabled,"writable":s.audio_enabled&&s.source==Source::Slider,
            "balance":s.balance,"game":s.game,"chat":s.chat})
        };
        if matches!(op, Command::Mix) {
            return call(input).state.map(summary).ok_or("unavailable");
        }
        self.claim("mix")?;
        let result = (|| {
            self.permitted()?;
            let response = call(input);
            if matches!(
                response.error,
                Some(crate::chatmix::Error::AudioDisabled | crate::chatmix::Error::HardwareDial)
            ) {
                return Err("inactive");
            }
            let state = response
                .state
                .filter(|_| response.ok)
                .ok_or("unavailable")?;
            self.mix = true;
            Ok(summary(state))
        })();
        if result.is_err() && !self.mix {
            self.release("mix")
        }
        result
    }
    #[cfg(not(windows))]
    fn audio(&mut self, _: Command) -> Outcome {
        Err("unsupported")
    }
    fn stop_mix(&mut self) {
        if std::mem::take(&mut self.mix) {
            #[cfg(windows)]
            {
                use crate::chatmix::{Request, call};
                call(Request::End {
                    owner: self.mix_owner(),
                });
            }
            self.release("mix");
        }
    }
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        for id in self.layouts.keys() {
            let _ = screen::override_layout(id, None);
            self.release(&screen_id(id));
        }
        self.stop_lighting();
        self.stop_mix();
    }
}

/// Bound the entire frame, even when a client trickles one byte at a time.
/// Keeping the deadline below the screen lease also bounds abandoned overrides.
pub(super) struct FrameReader {
    socket: TcpStream,
    deadline: Instant,
    cancelled: Option<Arc<AtomicBool>>,
}
impl FrameReader {
    pub(super) fn new(
        socket: &TcpStream,
        ttl: Duration,
        cancelled: Option<Arc<AtomicBool>>,
    ) -> io::Result<Self> {
        Ok(Self {
            socket: socket.try_clone()?,
            deadline: Instant::now() + ttl,
            cancelled,
        })
    }
}
impl Read for FrameReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if self
                .cancelled
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Acquire))
            {
                return Ok(0);
            }
            let left = self.deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let step = if self.cancelled.is_some() {
                left.min(Duration::from_millis(100))
            } else {
                left
            };
            self.socket.set_read_timeout(Some(step))?;
            match self.socket.read(buf) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                result => return result,
            }
        }
    }
}
fn line(reader: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut buffer = Vec::new();
    reader.take(MAX_LINE + 1).read_until(b'\n', &mut buffer)?;
    if buffer.len() as u64 > MAX_LINE || !buffer.ends_with(b"\n") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(buffer)
}

pub(super) struct Client {
    owner: u32,
    socket: TcpStream,
    cancelled: Arc<AtomicBool>,
}
#[cfg(test)]
#[derive(Default)]
pub(super) struct Pause {
    pub gate: Mutex<Option<(SyncSender<()>, Receiver<()>)>>,
    pub applied: AtomicUsize,
}
pub(super) fn disconnect(shared: &Shared, program: Option<u32>) {
    for client in lock(&shared.sdk).values() {
        if program.is_none_or(|id| id == client.owner) {
            client.cancelled.store(true, Ordering::Release);
            let _ = client.socket.shutdown(std::net::Shutdown::Both);
        }
    }
}
struct Ticket<'a>(&'a Shared, usize);
impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        lock(&self.0.sdk).remove(&self.1);
    }
}

pub(super) fn serve(mut stream: TcpStream, shared: &Shared, program: Program) -> io::Result<()> {
    if !stream.peer_addr()?.ip().is_loopback() {
        return respond(
            stream,
            &Response::error(403, "SDK sessions require a local connection"),
        );
    }
    let handler = |call| (shared.handler)(call, program.clone());
    let session = Session::new(program.access);
    {
        let active = lock(&shared.programs);
        let mut clients = lock(&shared.sdk);
        if shared.stopped.load(Ordering::SeqCst) || !active.list.contains(&program) {
            return Ok(());
        }
        if clients.len() >= 12
            || clients
                .values()
                .filter(|client| client.owner == program.id)
                .count()
                >= 3
        {
            drop(clients);
            drop(active);
            return respond(stream, &Response::error(429, "too many sessions"));
        }
        clients.insert(
            session.id,
            Client {
                owner: program.id,
                socket: stream.try_clone()?,
                cancelled: session.cancelled.clone(),
            },
        );
    }
    let _ticket = Ticket(shared, session.id);
    let mut session = session;
    session.handler = Some(&handler);
    stream.write_all(
        b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: ngine-sdk/1\r\n\r\n",
    )?;
    let mut input = BufReader::new(FrameReader::new(
        &stream,
        TTL,
        Some(session.cancelled.clone()),
    )?);
    let Ok(hello) = serde_json::from_slice::<Hello>(&line(&mut input)?) else {
        return stream.write_all(b"{\"error\":\"invalid_hello\"}\n");
    };
    if !hello.versions.contains(&1) {
        return stream.write_all(b"{\"error\":\"incompatible_version\"}\n");
    }
    let mut features = Vec::new();
    match program.access {
        Access::Lighting => features.push("lighting"),
        Access::Batteries => features.push("batteries"),
        Access::GameProfiles => features.push("game_profiles"),
        _ => {}
    }
    if program.access.screens() {
        features.push("screens")
    }
    if cfg!(windows) && program.access.chatmix() {
        features.push("chatmix")
    }
    writeln!(
        stream,
        "{}",
        json!({"version":1,"capabilities":features,"lease_ms":TTL.as_millis(),"max_line":MAX_LINE,"rate":MAX_CALLS})
    )?;
    loop {
        let started = Instant::now();
        input.get_mut().deadline = started + TTL;
        let data = match line(&mut input) {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                let _ = stream.write_all(b"{\"error\":\"invalid_frame\"}\n");
                break;
            }
            Err(e) => return Err(e),
        };
        if shared.stopped.load(Ordering::SeqCst)
            || started.elapsed() > TTL
            || !lock(&shared.programs).list.iter().any(|p| p == &program)
        {
            break;
        }
        if !has_time(shared, program.id) {
            stream.write_all(b"{\"error\":\"rate_limited\"}\n")?;
            break;
        }
        let Ok(op) = serde_json::from_slice::<Command>(&data) else {
            stream.write_all(b"{\"error\":\"invalid_command\"}\n")?;
            break;
        };
        if matches!(op, Command::Close) {
            break;
        }
        // Bytes can already be in BufReader when the socket is closed.
        // Re-check the revocable grant at the commit point for every command.
        #[cfg(test)]
        if let Some((entered, resume)) = lock(&shared.sdk_test.gate).take() {
            let _ = entered.send(());
            let _ = resume.recv_timeout(Duration::from_secs(5));
        }
        if session.permitted().is_err() {
            break;
        }
        #[cfg(test)]
        shared.sdk_test.applied.fetch_add(1, Ordering::SeqCst);
        let reply = match session.process(op) {
            Ok(data) => json!({"ok":data}),
            Err(error) => json!({"error":error}),
        };
        if session.permitted().is_err() {
            break;
        }
        writeln!(stream, "{reply}")?;
    }
    drop(session);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_keys_do_not_inherit_grants_and_sdk_rejects_file_paths() {
        for access in [Access::Read, Access::Control] {
            assert!(!access.screens() && !access.chatmix());
        }
        assert_eq!(
            Session::new(Access::Chatmix).handle(Command::Screens),
            Err("forbidden")
        );
        assert_eq!(
            Session::new(Access::Screens).handle(Command::Center),
            Err("forbidden")
        );
        let file: Item =
            serde_json::from_value(json!({"kind":"media","text":"private.png"})).unwrap();
        assert!(file.widget().is_err());
    }
    #[test]
    fn lighting_leases_are_exclusive_and_other_grants_have_no_control() {
        let _serial = lock(&TEST_LIGHTING);
        use std::sync::atomic::AtomicUsize;
        static RELEASED: AtomicUsize = AtomicUsize::new(0);
        let mut client = Session::new(Access::Lighting);
        client.handler = Some(&|op| {
            if matches!(op, Call::SessionLighting { change: None, .. }) {
                RELEASED.fetch_add(1, Ordering::Relaxed);
            }
            if let Call::SessionLighting {
                change: Some(change),
                ..
            } = op
                && change.brightness.is_some_and(|x| x > 1.0)
            {
                return Err(Refusal::Invalid("brightness"));
            }
            Ok(json!({}))
        });
        let cmd = || Command::SetLighting {
            effect: None,
            brightness: Some(0.5),
            colour: None,
            enabled: Some(true),
        };
        assert!(client.handle(cmd()).is_ok());
        assert_eq!(
            client.handle(Command::SetLighting {
                effect: None,
                brightness: Some(2.0),
                colour: None,
                enabled: None
            }),
            Err("invalid_value")
        );
        assert!(owns_lighting(client.id));
        let mut other = Session::new(Access::Lighting);
        assert_eq!(other.handle(cmd()), Err("busy"));
        assert_eq!(
            Session::new(Access::Batteries).handle(cmd()),
            Err("forbidden")
        );
        assert_eq!(
            Session::new(Access::GameProfiles).handle(Command::Batteries),
            Err("forbidden")
        );
        preempt_lighting(client.id);
        assert!(!owns_lighting(client.id));
        drop(client);
        assert_eq!(RELEASED.load(Ordering::Relaxed), 1);
        assert_ne!(other.handle(cmd()), Err("busy"));
    }
    #[test]
    fn deadline_applies_even_when_more_bytes_are_available() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut writer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (socket, _) = listener.accept().unwrap();
        let mut inbound = FrameReader {
            socket,
            deadline: Instant::now() + TTL,
            cancelled: None,
        };
        writer.write_all(b"{}").unwrap();
        let mut byte = [0];
        inbound.read_exact(&mut byte).unwrap();
        inbound.deadline = Instant::now();
        writer.write_all(b"\n").unwrap();
        assert_eq!(
            inbound.read(&mut byte).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
    }
    #[test]
    fn stable_frame_and_command_boundaries() {
        assert!(line(&mut &b"{}"[..]).is_err());
        assert!(line(&mut &vec![0; MAX_LINE as usize + 1][..]).is_err());
        assert!(serde_json::from_str::<Command>(r#"{"op":"balance","value":-42}"#).is_ok());
        assert!(serde_json::from_str::<Command>(r#"{"op":"follow","route":42}"#).is_err());
    }
    #[test]
    fn monitor_disconnect_cannot_consume_a_mix_command_or_heartbeat() {
        let id = format!("disconnected-test-screen-{}", std::process::id());
        let mut session = Session::new(Access::ScreensChatmix);
        session.layouts.insert(id.clone(), Layout::default());
        let result = session.process(Command::ReleaseMix);
        #[cfg(windows)]
        assert_eq!(result, Ok(json!({})));
        #[cfg(not(windows))]
        assert_eq!(result, Err("unsupported"));
        assert!(session.layouts.is_empty());
        session.layouts.insert(id, Layout::default());
        assert_eq!(session.process(Command::Ping), Ok(json!({})));
        assert!(session.layouts.is_empty());
    }
    #[test]
    fn lost_device_and_abrupt_client_exit_clear_leases() {
        let id = format!("test-screen-{}", std::process::id());
        let key = screen_id(&id);
        let mut first = Session::new(Access::Screens);
        let mut second = Session::new(Access::Screens);
        first.claim(&key).unwrap();
        first.layouts.insert(id.clone(), Layout::default());
        assert_eq!(second.claim(&key), Err("busy"));
        assert_eq!(first.check_displays(|_| false), Err("screen_disconnected"));
        second.claim(&key).unwrap();
        second.layouts.insert(id.clone(), Layout::default());
        drop(second);
        first.claim(&key).unwrap();
        first.release(&key);
    }
    #[test]
    fn only_the_owner_can_release_a_resource() {
        let a = Session::new(Access::Screens);
        let b = Session::new(Access::Screens);
        a.claim("display-test").unwrap();
        b.release("display-test");
        assert_eq!(b.claim("display-test"), Err("busy"));
        a.release("display-test");
        b.claim("display-test").unwrap();
        b.release("display-test");
    }
}
