//! All enabled listeners feed the same serialized game state. Each port can
//! fail independently, for instance when GG or Chroma already owns its service.
use super::*;
use address::AddressFile;
use game::{chroma::Chroma, lightsync::Lightsync};
mod address;
mod browser;
#[cfg(test)]
mod tests;
mod tls;

#[derive(Default)]
pub(crate) struct Servers {
    steel: Option<Running>,
    displaced: bool,
    chroma: Option<Running>,
    secure: tls::Listeners,
    api: Option<Running>,
    #[cfg(windows)]
    lgs: Option<game::logi_pipe::Listener>,
    api_mask: u8,
    pub failures: u8,
}

impl Servers {
    // Both the local SteelSeries controls and a shared RGB group use this
    // single receiver. Neither depends on a device being present.
    fn update_steel(
        &mut self,
        games: &Arc<Mutex<GameSense>>,
        shared: u8,
        local: bool,
        gg: bool,
        properties: &Path,
        changed: impl Fn() + Send + 'static,
    ) -> Result<()> {
        let wanted = local || shared & Source::GameSense.mask() != 0;
        games.lock().unwrap().shared_only = !local;
        if !wanted || gg {
            self.displaced = false;
        } else if let Some(server) = &self.steel {
            let file = server
                .address_file
                .as_ref()
                .context("brak adresu GameSense")?;
            if file.owns()? {
                return Ok(());
            }
            // GG may publish its new address before process detection catches
            // up. Don't take it back on the next timer tick.
            self.displaced = true;
        }
        // Stop accepting requests before clearing just the GameSense lane.
        // Joining a worker while holding the games mutex could deadlock.
        if self.steel.take().is_some() {
            games.lock().unwrap().clear();
        }
        if !wanted {
            return Ok(());
        }
        ensure!(!gg, "zamknij SteelSeries GG, bo gry łączą się teraz z nim");
        ensure!(!self.displaced, "inny program zmienił adres GameSense");
        self.steel = Some(start(games.clone(), properties, changed)?);
        Ok(())
    }

    pub fn update(
        &mut self,
        games: &Arc<Mutex<GameSense>>,
        shared: u8,
        local: bool,
        gg: bool,
        changed: impl Fn() + Clone + Send + Sync + 'static,
    ) -> Option<String> {
        self.failures = 0;
        let error = self
            .update_steel(
                games,
                shared,
                local,
                gg,
                &properties_path(),
                changed.clone(),
            )
            .err()
            .map(|e| e.to_string());
        if error.is_some() {
            self.failures |= Source::GameSense.mask();
        }

        if shared & Source::Chroma.mask() == 0 {
            let running = self.chroma.take().is_some() || self.secure.available();
            self.secure = tls::Listeners::default();
            if running {
                games
                    .lock()
                    .unwrap()
                    .router
                    .remove(Source::Chroma, Instant::now());
            }
        } else {
            self.secure.update(games, changed.clone());
            if self.chroma.is_none() {
                self.chroma = listen(
                    games.clone(),
                    Endpoint::Chroma(Chroma::default()),
                    54235,
                    None,
                    changed.clone(),
                )
                .ok();
            }
            if self.chroma.is_none() && !self.secure.available() {
                self.failures |= Source::Chroma.mask();
            }
        }

        // The vendor pipe is independent of port 49381. A busy JSON bridge
        // must never prevent an unmodified LGS client from reaching us.
        #[cfg(windows)]
        if shared & Source::Lightsync.mask() == 0 {
            self.lgs.take();
        } else if self.lgs.is_none() {
            match game::logi_pipe::start(lgs_callback(games.clone(), changed.clone())) {
                Ok(listener) => self.lgs = Some(listener),
                Err(_) => self.failures |= Source::Lightsync.mask(),
            }
        }

        let api = shared & (Source::Ngine.mask() | Source::Lightsync.mask());
        if self.api_mask != api {
            self.api.take();
            self.api_mask = api;
            let mut games = games.lock().unwrap();
            games.router.remove_bridge(Instant::now());
            games.router.remove(Source::Ngine, Instant::now());
        }
        if api != 0 && self.api.is_none() {
            match listen(
                games.clone(),
                Endpoint::Api(api, Lightsync::default()),
                49381,
                None,
                changed,
            ) {
                Ok(server) => self.api = Some(server),
                Err(_) => {
                    #[cfg(windows)]
                    {
                        self.failures |= api & Source::Ngine.mask();
                    }
                    #[cfg(not(windows))]
                    {
                        self.failures |= api;
                    }
                }
            }
        }
        error
    }
}

#[cfg(windows)]
fn lgs_callback(
    games: Arc<Mutex<GameSense>>,
    changed: impl Fn() + Send + 'static,
) -> impl Fn(Input, Option<game::identity::Process>) + Send + 'static {
    move |mut input, process| {
        if let Some(process) = process {
            input.game = process.game_key();
        }
        let accepted = games
            .lock()
            .unwrap()
            .router
            .ingest(input, Instant::now(), Duration::from_secs(5))
            .is_ok();
        if accepted {
            changed();
        }
    }
}

enum Endpoint {
    Steel,
    Chroma(Chroma),
    Api(u8, Lightsync),
}

pub(super) struct Running {
    server: Arc<Server>,
    thread: Option<JoinHandle<()>>,
    address_file: Option<AddressFile>,
}

pub(super) fn start(
    games: Arc<Mutex<GameSense>>,
    properties: &Path,
    changed: impl Fn() + Send + 'static,
) -> Result<Running> {
    listen(games, Endpoint::Steel, 0, Some(properties), changed)
}

fn listen(
    games: Arc<Mutex<GameSense>>,
    endpoint: Endpoint,
    port: u16,
    properties: Option<&Path>,
    changed: impl Fn() + Send + 'static,
) -> Result<Running> {
    listen_with_origin(
        games,
        endpoint,
        port,
        properties,
        changed,
        browser::configured(),
    )
}

fn listen_with_origin(
    games: Arc<Mutex<GameSense>>,
    mut endpoint: Endpoint,
    port: u16,
    properties: Option<&Path>,
    changed: impl Fn() + Send + 'static,
    origin: Option<String>,
) -> Result<Running> {
    let origin = origin.filter(|_| matches!(endpoint, Endpoint::Chroma(_)));
    let server = Arc::new(Server::http(("127.0.0.1", port)).map_err(|e| anyhow!("{e}"))?);
    let port = server.server_addr().to_ip().context("brak adresu")?.port();
    let address_file = properties
        .map(|path| AddressFile::replace(path, port))
        .transpose()?;
    let listening = server.clone();
    let thread = thread::spawn(move || {
        for mut request in listening.incoming_requests() {
            let cors = browser::check(origin.as_deref(), &request);
            let result = match &cors {
                Ok(allowed) => serve(&games, &mut endpoint, &mut request, port, allowed.is_some()),
                Err(_) => Err(anyhow!("browser origin denied")),
            };
            let (status, answer) = match result {
                Ok((answer, dirty)) => {
                    if dirty {
                        changed();
                    }
                    (200, answer)
                }
                Err(error) => (400, json!({"error":error.to_string()})),
            };
            let mut response = Response::from_string(answer.to_string())
                .with_header(
                    tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap(),
                )
                .with_status_code(status);
            if let Ok(Some(origin)) = cors {
                for (name, value) in browser::headers(origin) {
                    response.add_header(tiny_http::Header::from_bytes(name, value).unwrap());
                }
            }
            let _ = request.respond(response);
        }
    });
    Ok(Running {
        server,
        thread: Some(thread),
        address_file,
    })
}

fn serve(
    games: &Mutex<GameSense>,
    endpoint: &mut Endpoint,
    request: &mut Request,
    port: u16,
    web: bool,
) -> Result<(Value, bool)> {
    use std::io::Read;
    let header = |name| {
        request
            .headers()
            .iter()
            .find(|h| h.field.equiv(name))
            .map(|h| h.value.as_str())
    };
    ensure!(
        request
            .headers()
            .iter()
            .filter(|h| h.field.equiv("Host"))
            .count()
            == 1,
        "invalid host"
    );
    let host = header("Host").context("missing host")?;
    ensure!(
        host == format!("127.0.0.1:{port}")
            || host.eq_ignore_ascii_case(&format!("localhost:{port}")),
        "invalid host"
    );
    if web && *request.method() == Method::Options {
        ensure!(
            request.url().trim_end_matches('/') == "/razer/chromasdk"
                || request.url().starts_with("/chromasdk/"),
            "unknown path"
        );
        return Ok((json!({}), false));
    }
    // Older clients may probe batch support before sending any game data.
    // A GET is allowed only on this read-only capability probe.
    if matches!(endpoint, Endpoint::Steel)
        && *request.method() == Method::Get
        && request.url().trim_end_matches('/') == "/supports_multiple_game_events"
    {
        return Ok((json!({}), false));
    }
    if !matches!(endpoint, Endpoint::Chroma(_)) {
        ensure!(*request.method() == Method::Post, "POST required");
    }
    if matches!(endpoint, Endpoint::Api(..)) {
        ensure!(
            header("Content-Type").is_some_and(|s| s
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/json")),
            "JSON required"
        );
    }
    ensure!(
        request
            .body_length()
            .is_none_or(|n| n <= BODY_LIMIT as usize),
        "request too large"
    );
    let mut bytes = Vec::new();
    request
        .as_reader()
        .take(BODY_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= BODY_LIMIT as usize, "request too large");
    let mut body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)?
    };
    let path = request.url().trim_end_matches('/');
    // Optional NGine extension for cooperating writers. Neither a vendor effect
    // ID nor a color is an occurrence. Control messages cannot carry actions.
    let tagged = match endpoint {
        Endpoint::Chroma(_) => {
            *request.method() == Method::Put
                && !path.ends_with("/heartbeat")
                && !path.ends_with("/effect/remove")
        }
        Endpoint::Api(..) => matches!(
            path,
            "/v1/lightsync/lighting" | "/v1/lightsync/bitmap" | "/v1/lightsync/key"
        ),
        _ => false,
    };
    let action = tagged_report(&mut body, tagged && !web)?;
    // Identify clients while the loopback connection is still established.
    // Chroma and the JSON bridge keep the binding for the session, so their
    // animation frames never need to enumerate connections.
    let peer = || game::identity::client(request.remote_addr().copied()?, port);
    let bind_game = |body: &mut Value| -> Option<String> {
        let field = body.get_mut("game")?;
        let name = field.as_str().filter(|s| game::valid_name(s))?;
        let key = peer()?.game_key();
        let declared = name.to_owned();
        *field = Value::String(key);
        Some(declared)
    };
    let now = Instant::now();
    let (answer, input, ttl) = match endpoint {
        Endpoint::Steel => {
            let display = bind_game(&mut body);
            let mut gs = games.lock().unwrap();
            let dirty = gs.handle_from(path, &body, Instant::now(), display.is_some() && !web)?;
            if let Some(declared) = display
                && let Some(game) = gs.games.get_mut(body["game"].as_str().unwrap_or_default())
            {
                game.title.get_or_insert(declared);
            }
            return Ok((json!({}), dirty));
        }
        Endpoint::Chroma(adapter) => {
            let (reply, input) =
                adapter.request(request.method().as_str(), path, &body, now, port)?;
            if let Some(stream) = reply["sessionid"].as_u64()
                && let Some(process) = peer()
            {
                adapter.bind_process(stream, &process);
            }
            (reply, input, TIMEOUT)
        }
        Endpoint::Api(mask, adapter) if path.starts_with("/v1/lightsync/") => {
            ensure!(*mask & Source::Lightsync.mask() != 0, "LIGHTSYNC disabled");
            if path == "/v1/lightsync/init" {
                bind_game(&mut body);
            }
            let (reply, input) = adapter.request(path, &body, now)?;
            (reply, input, Duration::from_secs(5))
        }
        Endpoint::Api(mask, _) => {
            ensure!(*mask & Source::Ngine.mask() != 0, "NGine API disabled");
            let bound = path != "/v1/events" && bind_game(&mut body).is_some();
            let key = (bound && !web && path == "/v1/event" && body["id"].is_u64())
                .then(|| body["game"].as_str().unwrap_or_default().to_owned());
            let mut gs = games.lock().unwrap();
            let before = gs.router.latest_event_id();
            let reply = gs.router.request(path, body, Instant::now())?;
            if let Some(key) = key
                && let Some(id) = reply["event_id"].as_u64()
            {
                gs.forward_clips(&key, before, &[id], &[Some(0)]);
            }
            return Ok((reply, path != "/v1/events"));
        }
    };
    let dirty = input.is_some();
    if let Some(input) = input {
        let action = action.map(|tag| (tag, peer().is_some_and(|p| p.game_key() == input.game)));
        ingest(games, input, ttl, action)?;
    }
    Ok((answer, dirty))
}

/// The same optional action envelope is understood on every lighting
/// transport. Color payloads and browser-originated frames remain visual only.
fn tagged_report(body: &mut Value, allowed: bool) -> Result<Option<Report>> {
    if !allowed {
        return Ok(None);
    }
    body.as_object_mut()
        .and_then(|b| b.remove("ngine"))
        .map(serde_json::from_value::<Report>)
        .transpose()?
        .map(Report::normalized)
        .transpose()
}

fn ingest(
    games: &Mutex<GameSense>,
    input: Input,
    ttl: Duration,
    action: Option<(Report, bool)>,
) -> Result<()> {
    let mut state = games.lock().unwrap();
    let now = Instant::now();
    let source = input.source;
    let name = action.as_ref().map(|_| input.game.clone());
    state.router.ingest(input, now, ttl)?;
    if let (Some(name), Some((action, bound))) = (name, action) {
        let keyed = !matches!(action, Report::Pulse { .. });
        let before = state.router.latest_event_id();
        let ids = state.router.reports(&name, source, vec![action], now)?;
        if bound && keyed {
            state.forward_clips(&name, before, &ids, &[Some(0)]);
        }
    }
    Ok(())
}

impl Drop for Running {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        if let Some(file) = &self.address_file
            && let Err(error) = file.restore()
        {
            ngine_core::trace::error("GameSense", format_args!("coreProps.json: {error:#}"));
        }
    }
}
