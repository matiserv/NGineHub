//! Strona lamp: lista dodanych, szukanie w sieci, dodawanie po adresie
//! i łączenie z urządzeniami, które chcą zgody.

use std::{
    io,
    net::IpAddr,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, AnyView, App, Context, Entity, IntoElement, Render, Window, div, prelude::*,
};
use ngine_core::t;
mod provider;
pub use provider::*;

use crate::{
    Integration, Inventory,
    device_panel::{self, Device, Editor},
    field::{FieldEditor, text_field},
    icons::Icon,
    selected_device,
    widgets::*,
};
use ngine_core::lights::channels::Order;

/// Tyle czasu ma użytkownik, żeby podejść do lampy i nacisnąć przycisk.
const PATIENCE: Duration = Duration::from_secs(60);
const AGAIN: Duration = Duration::from_millis(1500);
/// Tak często strona sprawdza, co wątki w tle wiedzą o lampach.
const LOOK: Duration = Duration::from_secs(3);

/// Show an already returned error without discovery, device polling or a
/// background refresh. The preview provider supplies only static form data.
#[cfg(debug_assertions)]
pub fn preview<P: Provider>(
    title: &'static str,
    failure: Failure,
    cx: &mut App,
) -> crate::panel::PanelView {
    let manager = cx.new(|cx| {
        let mut manager = Manager::<P>::initial(cx);
        manager.notice = Some(failure.into());
        manager
    });
    crate::panel::PanelView::new(cx.new(|_| Page::<P> {
        title,
        device: manager.clone().into(),
        manager,
        chosen: None,
    }))
}

pub fn mount<P: Provider>(
    integration: &'static Integration,
    connected: fn() -> Vec<Device>,
    tab: Option<&str>,
    cx: &mut App,
) -> crate::panel::PanelView {
    let chosen = selected_device(cx).map(str::to_owned);
    let manager = cx.new(Manager::<P>::new);
    let editor = Editor {
        id: "network-lights",
        title: t!("network.tab"),
        icon: Icon::Gear,
        kinds: &[],
        joins: None,
        group: None,
        view: crate::panel::PanelView::new(manager.clone()),
    };
    let device = device_panel::mount_with(integration, connected, tab, vec![editor], cx);
    crate::panel::PanelView::new(cx.new(|cx| {
        cx.observe(&manager, |_, _, cx| cx.notify()).detach();
        Page::<P> {
            title: integration.name,
            device: device.0,
            manager,
            chosen,
        }
    }))
}

/// Bez dodanej lampy zwykła strona prosiłaby o podłączenie urządzenia kablem.
struct Page<P: Provider> {
    title: &'static str,
    device: AnyView,
    manager: Entity<Manager<P>>,
    /// Lampa, dla której otwarto stronę. Można ją na tej stronie usunąć.
    chosen: Option<String>,
}

impl<P: Provider> Render for Page<P> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self
            .manager
            .read(cx)
            .config
            .as_ref()
            .is_ok_and(|config| match &self.chosen {
                Some(id) => config.light(id).is_some(),
                None => !config.lights.is_empty(),
            });
        if shown {
            return div().size_full().child(self.device.clone());
        }
        let page = panel_page()
            .child(heading(self.title, t!("network.summary")))
            .child(self.manager.clone());
        device_page("network-empty", page)
    }
}

/// Pola formularza trzymają tekst, bo w trakcie pisania liczba bywa pusta.
#[derive(Clone, PartialEq)]
struct Form {
    kind: Manual,
    address: String,
    everyone: bool,
    universe: String,
    channel: String,
    leds: String,
    priority: String,
    order: Order,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            kind: Manual::Wled,
            address: String::new(),
            everyone: false,
            universe: "1".into(),
            channel: "1".into(),
            leds: "60".into(),
            priority: "100".into(),
            order: Order::default(),
        }
    }
}

struct Edit {
    id: String,
    name: String,
    /// Tylko Govee.
    segments: Option<String>,
    leds: Option<String>,
}

#[derive(Clone)]
enum Task {
    Idle,
    Searching,
    Adding,
    Pairing(Partner),
}

enum Notice {
    Good(String),
    Bad(String),
    Read(io::Error),
}

impl From<Failure> for Notice {
    fn from(error: Failure) -> Self {
        use Failure::*;
        let text = match error {
            Read(reason) => return Self::Read(reason),
            Write(reason) if reason.kind() == io::ErrorKind::PermissionDenied => {
                t!("network.write_denied")
            }
            Write(_) => t!("network.not_saved"),
            Changed => t!("network.changed"),
            Conflict => t!("network.wrong.conflict"),
            Search => t!("network.search_failed"),
            Silent => t!("network.silent"),
            PairSilent => t!("network.pair.silent"),
            NoPanels => t!("network.pair.no_panels"),
            Refused => t!("network.pair.refused"),
            Credentials => t!("network.pair.credentials"),
            Invalid(field) => explain(field),
            Sender => t!("network.sender_failed"),
            Address => t!("network.wrong.address"),
            PortBusy => t!("network.govee.port"),
            NoLamp => t!("network.govee.silent"),
            OtherDevice => t!("network.wled.other"),
        };
        Self::Bad(text.into())
    }
}

impl Trouble {
    fn advice(self) -> &'static str {
        match self {
            Self::Silent => t!("network.trouble.silent_advice"),
            Self::Pair => t!("network.trouble.pair_advice"),
            Self::Gone => t!("network.trouble.gone_advice"),
            Self::Busy => t!("network.trouble.busy_advice"),
        }
    }
}

/// Kolejny numer unieważnia zarówno spóźnioną odpowiedź, jak i zaplanowaną próbę.
#[derive(Default)]
struct Requests(u64);

impl Requests {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(1);
        self.0
    }

    fn current(&self, id: u64) -> bool {
        self.0 == id
    }
}

struct Manager<P: Provider> {
    controls: Controls<Self>,
    config: io::Result<Config>,
    results: Option<Results<P::Addition>>,
    task: Task,
    /// Wynik przerwanej pracy ma stary numer i nikogo już nie obchodzi.
    requests: Requests,
    notice: Option<Notice>,
    troubles: Troubles,
    form: Form,
    edit: Option<Edit>,
    removing: Option<String>,
}

impl<P: Provider> std::ops::Deref for Manager<P> {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}

impl<P: Provider> std::ops::DerefMut for Manager<P> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

fn read_error(error: &io::Error, path: io::Result<std::path::PathBuf>) -> String {
    if error.kind() == io::ErrorKind::InvalidData
        && let Ok(path) = path
    {
        t!("network.broken", path.display())
    } else {
        t!("network.read_error").into()
    }
}

impl<P: Provider> Manager<P> {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                let updated = view.update(cx, |view: &mut Self, cx| {
                    let now = P::troubles();
                    if now != view.troubles {
                        view.troubles = now;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }
        })
        .detach();
        Self::initial(cx)
    }

    fn initial(cx: &mut Context<Self>) -> Self {
        Self {
            controls: Controls::new(cx),
            config: P::load(),
            results: None,
            task: Task::Idle,
            requests: Requests::default(),
            notice: None,
            troubles: P::troubles(),
            form: Form {
                kind: P::METHODS.first().map_or(Manual::Wled, |x| x.0),
                ..Form::default()
            },
            edit: None,
            removing: None,
        }
    }

    fn is_idle(&self) -> bool {
        matches!(self.task, Task::Idle)
    }

    /// Po każdej zmianie listy hub skanuje sprzęt od nowa, a strona urządzenia
    /// czyta układ diod.
    fn accept(&mut self, config: Config, cx: &mut Context<Self>) {
        self.config = Ok(config);
        Inventory::refresh(cx);
        cx.defer(device_panel::reload);
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        self.results = None;
        match P::load() {
            Ok(config) => self.accept(config, cx),
            Err(error) => self.config = Err(error),
        }
    }

    fn change(&mut self, cx: &mut Context<Self>, change: Change<P::Addition>) -> bool {
        if !self.is_idle() {
            return false;
        }
        self.notice = None;
        match P::change(change) {
            Ok(config) => {
                self.accept(config, cx);
                true
            }
            Err(error) => {
                self.notice = Some(error.into());
                false
            }
        }
    }

    fn add(&mut self, light: Candidate<P::Addition>, cx: &mut Context<Self>) {
        if self.change(cx, Change::Add(light.data)) {
            self.notice = Some(Notice::Good(t!("network.added", light.name)));
        }
    }

    /// Rozmowa z siecią trwa sekundy, więc nigdy nie blokuje okna.
    fn work<T: Send + 'static>(
        &mut self,
        task: Task,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        if !self.is_idle() {
            return;
        }
        let turn = self.requests.next();
        self.task = task;
        self.notice = None;
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move { work() }).await;
            let _ = view.update(cx, |view, cx| {
                if view.requests.current(turn) {
                    view.task = Task::Idle;
                    done(view, result, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn stop(&mut self) {
        self.requests.next();
        self.notice = match self.task {
            Task::Pairing(_) => Some(Notice::Good(t!("network.pair.stopped").into())),
            Task::Searching => Some(Notice::Good(t!("network.cancelled").into())),
            _ => None,
        };
        self.task = Task::Idle;
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        if !self.is_idle() {
            return;
        }
        self.results = None;
        self.discover(None, cx);
    }

    fn discover(&mut self, bridge: Option<String>, cx: &mut Context<Self>) {
        let areas_only = bridge.is_some();
        self.work(
            Task::Searching,
            cx,
            move || P::search(areas_only),
            move |view, scan, cx| match scan.and_then(P::accept) {
                Ok(Discovery {
                    config,
                    mut results,
                }) => {
                    if let Some(bridge) = bridge {
                        view.notice = Some(if results.silent.contains(&bridge) {
                            Notice::Bad(t!("network.silent").into())
                        } else if results.locked.contains(&bridge) {
                            Notice::Bad(Trouble::Pair.advice().into())
                        } else if !results.areas.iter().any(|area| area.bridge == bridge) {
                            Notice::Bad(t!("network.hue.no_areas").into())
                        } else {
                            Notice::Good(t!("network.hue.done").into())
                        });
                        if let Some(old) = view.results.take() {
                            results.found = old.found;
                            results.govee_blocked = old.govee_blocked;
                            results.incomplete = old.incomplete;
                        }
                    }
                    view.accept(config, cx);
                    view.troubles = P::troubles();
                    view.results = Some(results);
                }
                Err(Failure::Changed) => {
                    view.reload(cx);
                    view.notice = Some(Failure::Changed.into());
                }
                Err(error) => view.notice = Some(error.into()),
            },
        );
    }

    /// Pyta co półtorej sekundy, aż użytkownik naciśnie przycisk.
    fn pair(&mut self, partner: Partner, cx: &mut Context<Self>) {
        if !self.is_idle() {
            return;
        }
        let turn = self.requests.next();
        self.task = Task::Pairing(partner.clone());
        self.notice = None;
        cx.spawn(async move |view, cx| {
            let until = Instant::now() + PATIENCE;
            loop {
                if !view
                    .update(cx, |view, _| view.requests.current(turn))
                    .unwrap_or(false)
                {
                    return;
                }
                let asked = partner.clone();
                let attempt = cx.background_spawn(async move { P::pair(&asked) }).await;
                let is_late = Instant::now() >= until;
                let goes_on = view.update(cx, |view, cx| {
                    if !view.requests.current(turn) {
                        return false;
                    }
                    let wait = matches!(attempt, Ok(None)) && !is_late;
                    if !wait {
                        view.paired(attempt, cx);
                        cx.notify();
                    }
                    wait
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
                cx.background_executor().timer(AGAIN).await;
            }
        })
        .detach();
    }

    fn paired(&mut self, attempt: Result<Option<P::Addition>, Failure>, cx: &mut Context<Self>) {
        let partner = std::mem::replace(&mut self.task, Task::Idle);
        match attempt {
            Ok(None) => self.notice = Some(Notice::Bad(t!("network.pair.late").into())),
            Err(error) => self.notice = Some(error.into()),
            Ok(Some(added)) => {
                if !self.change(cx, Change::Add(added)) {
                    return;
                }
                self.troubles = P::troubles();
                if let Task::Pairing(Partner::Bridge(bridge)) = partner {
                    self.discover(Some(bridge.id), cx);
                } else {
                    self.notice = Some(Notice::Good(t!("network.pair.panels_done").into()));
                }
            }
        }
    }

    fn add_manually(&mut self, cx: &mut Context<Self>) {
        if !self.is_idle() {
            return;
        }
        let form = &self.form;
        let kind = form.kind;
        if kind == Manual::E131 && form.everyone {
            return self.add_e131(None, cx);
        }
        let requested = form.clone();
        let typed = form.address.clone();
        if typed.trim().is_empty() {
            self.notice = Some(Notice::Bad(t!("network.wrong.address").into()));
            return;
        }
        self.work(
            Task::Adding,
            cx,
            move || P::identify(kind, &typed),
            move |view, found, cx| {
                if requested != view.form {
                    return;
                }
                match found {
                    Ok(Target::Ready(light)) => view.add(light, cx),
                    Ok(Target::Panels(address)) => view.pair(Partner::Panels(address), cx),
                    Ok(Target::Stream(address)) => view.add_e131(Some(address), cx),
                    Err(error) => view.notice = Some(error.into()),
                }
            },
        );
    }

    fn add_e131(&mut self, address: Option<IpAddr>, cx: &mut Context<Self>) {
        match self
            .form
            .setup(address)
            .map_err(Failure::Invalid)
            .and_then(P::stream)
        {
            Ok(light) => self.add(light, cx),
            Err(error) => self.notice = Some(error.into()),
        }
    }

    fn save_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = &self.edit else { return };
        let segments = match edit.segments.as_deref().map(|text| text.trim().parse()) {
            None => None,
            Some(Ok(count @ 1..=u8::MAX)) => Some(count),
            Some(_) => {
                self.notice = Some(Notice::Bad(t!("network.wrong.segments").into()));
                return;
            }
        };
        let (id, name) = (edit.id.clone(), edit.name.clone());
        let Ok(leds) = edit
            .leds
            .as_deref()
            .map(|s| s.trim().parse::<u32>())
            .transpose()
        else {
            self.notice = Some(Notice::Bad(t!("network.wrong.leds").into()));
            return;
        };
        let saved = self.change(
            cx,
            Change::Edit {
                id,
                name,
                segments,
                leds,
            },
        );
        if saved {
            self.edit = None;
        }
    }

    /// Lampy dodane przez użytkownika.
    fn lights(&self, config: &Config, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if config.lights.is_empty() {
            return None;
        }
        let rows: Vec<_> = config
            .lights
            .iter()
            .map(|light| self.light(light, config, cx))
            .collect();
        Some(card(t!("network.lights")).children(rows))
    }

    fn light(&self, light: &Light, config: &Config, cx: &mut Context<Self>) -> gpui::Div {
        if let Some(edit) = self.edit.as_ref().filter(|edit| edit.id == light.id) {
            return self.editor(edit, cx);
        }
        let id = &light.id;
        let line = row().justify_between().gap_4().child(
            column()
                .min_w_0()
                .child(light.name.clone())
                .child(hint(light.details.clone())),
        );
        let buttons = if self.removing.as_ref() == Some(id) {
            let removed = id.clone();
            row()
                .gap_2()
                .child(button(
                    format!("{id}-remove-yes"),
                    t!("network.remove_yes"),
                    self.is_idle(),
                    cx,
                    move |view: &mut Self, cx| {
                        view.removing = None;
                        view.change(cx, Change::Remove(removed.clone()));
                    },
                ))
                .child(button(
                    format!("{id}-remove-no"),
                    t!("network.cancel"),
                    true,
                    cx,
                    |view, _| view.removing = None,
                ))
        } else {
            let edit = light.clone();
            let removed = id.clone();
            row()
                .gap_1()
                .child(icon_button(
                    format!("{id}-edit"),
                    Icon::Gear,
                    t!("network.edit"),
                    true,
                    cx,
                    move |view: &mut Self, _| {
                        view.edit = Some(Edit {
                            id: edit.id.clone(),
                            name: edit.name.clone(),
                            segments: edit.segments.map(|n| n.to_string()),
                            leds: edit.leds.map(|n| n.to_string()),
                        });
                    },
                ))
                .child(icon_button(
                    format!("{id}-remove"),
                    Icon::Trash,
                    t!("network.remove"),
                    true,
                    cx,
                    move |view, _| view.removing = Some(removed.clone()),
                ))
        };
        let trouble = self.troubles.get(id).copied();
        let again = trouble
            .filter(|trouble| *trouble == Trouble::Pair && self.is_idle())
            .and_then(|_| self.partner(light, config))
            .map(|partner| self.connect(format!("{id}-again"), partner, cx));
        column()
            .gap_2()
            .child(line.child(buttons))
            .children(
                light
                    .conflict
                    .then(|| warning(t!("network.wrong.conflict"))),
            )
            .children(trouble.map(|trouble| warning(trouble.advice())))
            .children(again.map(|again| row().child(again)))
    }

    /// Z kim połączyć się jeszcze raz, żeby ta lampa znów działała.
    fn partner(&self, light: &Light, config: &Config) -> Option<Partner> {
        if let Some((address, _)) = &light.panels {
            return Some(Partner::Panels(*address));
        }
        self.known_bridge(config.bridge(light.bridge.as_deref()?)?)
    }

    /// Mostek z listy. Adres z ostatniego szukania jest nowszy niż zapisany.
    fn known_bridge(&self, bridge: &Bridge) -> Option<Partner> {
        let mut found = self.results.iter().flat_map(|results| &results.found);
        let found = found.find_map(|one| match one {
            Found::Bridge(one) if one.id == bridge.id => Some(one.address),
            _ => None,
        });
        Some(Partner::Bridge(BridgeAddress {
            id: bridge.id.clone(),
            name: bridge.name.clone(),
            address: found.or(bridge.address)?,
        }))
    }

    fn editor(&self, edit: &Edit, cx: &mut Context<Self>) -> gpui::Div {
        let name = text_field(
            "network-name",
            &edit.name,
            t!("network.name"),
            self,
            cx,
            |view, text, _| {
                if let Some(edit) = &mut view.edit {
                    edit.name = text;
                }
            },
        );
        let leds = edit.leds.as_ref().map(|leds| {
            let field = text_field("network-edit-leds", leds, "1", self, cx, |view, text, _| {
                if let Some(edit) = &mut view.edit {
                    edit.leds = Some(text);
                }
            });
            labeled(t!("network.led_count"), field)
        });
        let segments = edit.segments.as_ref().map(|segments| {
            let field = text_field(
                "network-segments",
                segments,
                "1",
                self,
                cx,
                |view, text, _| {
                    if let Some(edit) = &mut view.edit {
                        edit.segments = Some(text);
                    }
                },
            );
            labeled(t!("network.segments"), field).child(hint(t!("network.segments_hint")))
        });
        let buttons = row()
            .gap_2()
            .child(primary(
                "network-save",
                Icon::Check,
                t!("network.save"),
                cx,
                Self::save_edit,
            ))
            .child(button(
                "network-edit-cancel",
                t!("network.cancel"),
                true,
                cx,
                |view, _| view.edit = None,
            ));
        column()
            .gap_3()
            .child(labeled(t!("network.name"), name))
            .children(segments)
            .children(leds)
            .child(buttons)
    }

    fn finder(&self, config: &Config, cx: &mut Context<Self>) -> gpui::Div {
        let mut finder = card(t!("network.add")).child(hint(t!("network.before")));
        finder = match &self.task {
            Task::Searching => finder.child(
                row()
                    .gap_3()
                    .flex_wrap()
                    .child(t!("network.searching"))
                    .child(button(
                        "network-search-cancel",
                        t!("network.cancel"),
                        true,
                        cx,
                        |view: &mut Self, _| view.stop(),
                    )),
            ),
            Task::Pairing(partner) => {
                let text = match partner {
                    Partner::Panels(_) => t!("network.pair.panels"),
                    Partner::Bridge(_) => t!("network.pair.bridge"),
                };
                finder.child(banner(text)).child(row().child(button(
                    "network-pair-cancel",
                    t!("network.cancel"),
                    true,
                    cx,
                    |view: &mut Self, _| view.stop(),
                )))
            }
            Task::Idle => finder.child(row().child(primary(
                "network-search",
                Icon::Refresh,
                t!("network.search"),
                cx,
                Self::search,
            ))),
            Task::Adding => finder,
        };
        let Some(results) = self.results.as_ref().filter(|_| self.is_idle()) else {
            return finder;
        };
        finder.children(self.offers(config, results, cx))
    }

    fn offers(
        &self,
        config: &Config,
        results: &Results<P::Addition>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let found = results.found.iter().filter(|found| found.is_new(config));
        let mut rows: Vec<AnyElement> = found
            .enumerate()
            .map(|(n, found)| self.offer(n, found, cx).into_any_element())
            .collect();
        let areas = results.areas.iter().map(|area| (area, area.light.clone()));
        let areas = areas.filter(|(_, light)| config.light(&light.id).is_none());
        rows.extend(
            areas
                .enumerate()
                .map(|(n, (area, light))| self.area(n, area, light, config, cx).into_any_element()),
        );
        if results.incomplete {
            rows.push(warning(t!("network.search_partial")).into_any_element());
        } else if rows.is_empty()
            && !results.govee_blocked
            && results.silent.is_empty()
            && results.locked.is_empty()
        {
            rows.push(hint(t!("network.nothing")).into_any_element());
        }
        rows.extend(self.bridges(config, results, cx));
        if results.govee_blocked {
            rows.push(warning(t!("network.govee.port")).into_any_element());
        }
        rows
    }

    fn offer(&self, n: usize, found: &Found<P::Addition>, cx: &mut Context<Self>) -> gpui::Div {
        let id = format!("network-found-{n}");
        match found {
            Found::Ready(light) => {
                let added = light.clone();
                let add = button_with(
                    id,
                    Icon::Plus,
                    t!("network.add_one"),
                    true,
                    cx,
                    move |view: &mut Self, cx| view.add(added.clone(), cx),
                );
                offer(light.name.clone(), light.details.clone(), add)
            }
            Found::Panels { address, name } => {
                let partner = Partner::Panels(*address);
                let address = address.ip();
                let hint = format!("Nanoleaf · {address} · {}", t!("network.needs_button"));
                offer(name.clone(), hint, self.connect(id, partner, cx))
            }
            Found::Bridge(bridge) => {
                let address = bridge.address;
                let hint = format!("Philips Hue · {address} · {}", t!("network.needs_button"));
                let partner = Partner::Bridge(bridge.clone());
                offer(bridge.name.clone(), hint, self.connect(id, partner, cx))
            }
        }
    }

    fn connect(&self, id: String, partner: Partner, cx: &mut Context<Self>) -> AnyElement {
        button_with(
            id,
            Icon::Right,
            t!("network.connect"),
            true,
            cx,
            move |view: &mut Self, cx| view.pair(partner.clone(), cx),
        )
    }

    fn area(
        &self,
        n: usize,
        area: &Area<P::Addition>,
        light: Candidate<P::Addition>,
        config: &Config,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let bridge = config
            .bridge(&area.bridge)
            .map_or("Philips Hue", |bridge| &bridge.name);
        let details = format!("{bridge} · {}", light.details);
        // Strefa bez lamp nie ma czym świecić.
        let is_usable = area.channels > 0;
        let name = light.name.clone();
        let add = button_with(
            format!("network-area-{n}"),
            Icon::Plus,
            t!("network.add_one"),
            is_usable,
            cx,
            move |view: &mut Self, cx| view.add(light.clone(), cx),
        );
        offer(name, details, add)
    }

    /// Połączony mostek, z którego nie dodano jeszcze żadnej strefy, można tu
    /// zapomnieć. Pozostałe znikają razem z ostatnią strefą.
    fn bridges(
        &self,
        config: &Config,
        results: &Results<P::Addition>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let used = |bridge: &Bridge| {
            config
                .lights
                .iter()
                .any(|light| light.bridge.as_ref() == Some(&bridge.id))
        };
        let idle = config.bridges.iter().filter(|bridge| !used(bridge));
        idle.map(|bridge| {
            let has_areas = results.areas.iter().any(|area| area.bridge == bridge.id);
            let is_locked = results.locked.contains(&bridge.id);
            let text = if is_locked {
                Trouble::Pair.advice()
            } else if results.silent.contains(&bridge.id) {
                t!("network.silent")
            } else if has_areas {
                t!("network.hue.connected")
            } else {
                t!("network.hue.no_areas")
            };
            let id = bridge.id.clone();
            let forget = button(
                format!("network-forget-{id}"),
                t!("network.forget"),
                true,
                cx,
                move |view: &mut Self, cx| {
                    view.change(cx, Change::Forget(id.clone()));
                },
            );
            let partner = self.known_bridge(bridge).filter(|_| is_locked);
            let again = partner
                .map(|partner| self.connect(format!("network-again-{}", bridge.id), partner, cx));
            let buttons = row().gap_2().children(again).child(forget);
            offer(bridge.name.clone(), text.into(), buttons).into_any_element()
        })
        .collect()
    }

    fn manual(&self, cx: &mut Context<Self>) -> gpui::Div {
        let form = &self.form;
        let kinds = P::METHODS;
        let kind = choices("network-kind", form.kind, kinds, cx, |view, kind, _| {
            view.form.kind = kind;
            view.notice = None;
        });
        let is_e131 = form.kind == Manual::E131;
        let needs_address = !(is_e131 && form.everyone);
        let address = needs_address.then(|| {
            let field = text_field(
                "network-address",
                &form.address,
                "192.168.1.50",
                self,
                cx,
                |view, text, _| view.form.address = text,
            );
            labeled(t!("network.address"), field)
        });
        let note = match form.kind {
            Manual::Wled => t!("network.manual.wled"),
            Manual::Govee => t!("network.manual.govee"),
            Manual::Nanoleaf => t!("network.manual.nanoleaf"),
            Manual::E131 => t!("network.manual.e131"),
        };
        let label = match (&self.task, form.kind) {
            (Task::Adding, _) => t!("network.asking"),
            (_, Manual::Nanoleaf) => t!("network.connect"),
            _ => t!("network.add_one"),
        };
        let add = button_with(
            "network-manual-add",
            Icon::Plus,
            label,
            self.is_idle(),
            cx,
            Self::add_manually,
        );
        card(t!("network.manual"))
            .child(kind)
            .child(hint(note))
            .children(is_e131.then(|| self.e131(cx)))
            .children(address)
            .child(row().child(add))
    }

    fn e131(&self, cx: &mut Context<Self>) -> gpui::Div {
        let form = &self.form;
        let target = choices(
            "network-target",
            form.everyone,
            &[
                (false, t!("network.one_address")),
                (true, t!("network.multicast")),
            ],
            cx,
            |view, everyone, _| view.form.everyone = everyone,
        );
        let mut number = |id: &'static str,
                          label: &'static str,
                          value: &str,
                          change: fn(&mut Form) -> &mut String| {
            let field = text_field(id, value, "", self, cx, move |view, text, _| {
                *change(&mut view.form) = text;
            });
            div().w_32().child(labeled(label, field))
        };
        let numbers = row()
            .flex_wrap()
            .gap_3()
            .child(number(
                "network-universe",
                t!("network.universe"),
                &form.universe,
                |form| &mut form.universe,
            ))
            .child(number(
                "network-channel",
                t!("network.channel"),
                &form.channel,
                |form| &mut form.channel,
            ))
            .child(number(
                "network-leds",
                t!("network.led_count"),
                &form.leds,
                |form| &mut form.leds,
            ))
            .child(number(
                "network-priority",
                t!("network.priority"),
                &form.priority,
                |form| &mut form.priority,
            ));
        let order = choices(
            "network-order",
            form.order,
            &Order::ALL.map(|order| (order, order.label())),
            cx,
            |view, order, _| view.form.order = order,
        );
        column()
            .gap_4()
            .child(target)
            .child(numbers)
            .child(labeled(t!("network.order"), order))
            .child(crate::measurements::channel_order(form.order))
    }
}

impl Form {
    fn setup(&self, address: Option<IpAddr>) -> Result<Stream, Wrong> {
        fn number<T: std::str::FromStr>(text: &str, wrong: Wrong) -> Result<T, Wrong> {
            text.trim().parse().map_err(|_| wrong)
        }
        let setup = Stream {
            address,
            universe: number(&self.universe, Wrong::Universe)?,
            channel: number(&self.channel, Wrong::Channel)?,
            leds: number(&self.leds, Wrong::Leds)?,
            order: self.order,
            priority: number(&self.priority, Wrong::Priority)?,
        };
        if setup.universe == 0 {
            return Err(Wrong::Universe);
        }
        if setup.channel == 0 {
            return Err(Wrong::Channel);
        }
        if setup.leds == 0 {
            return Err(Wrong::Leds);
        }
        Ok(setup)
    }
}

fn explain(wrong: Wrong) -> &'static str {
    match wrong {
        Wrong::Universe => t!("network.wrong.universe"),
        Wrong::Channel => t!("network.wrong.channel"),
        Wrong::Leds => t!("network.wrong.leds"),
        Wrong::Priority => t!("network.wrong.priority"),
    }
}

/// Znalezione urządzenie i jeden następny krok.
fn offer(name: String, details: String, action: impl IntoElement) -> gpui::Div {
    row()
        .justify_between()
        .gap_4()
        .child(column().min_w_0().child(name).child(hint(details)))
        .child(action)
}

impl<P: Provider> Render for Manager<P> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut page = column().gap_4();
        let unreadable = match &self.notice {
            Some(Notice::Read(error)) => Some(error),
            _ => self.config.as_ref().err(),
        };
        if let Some(error) = unreadable {
            page = page
                .child(banner(read_error(error, P::path())))
                .child(row().child(button_with(
                    "network-reload",
                    Icon::Refresh,
                    t!("network.reload"),
                    true,
                    cx,
                    Self::reload,
                )));
        } else if let Ok(config) = &self.config {
            page = match &self.notice {
                Some(Notice::Good(text)) => page.child(panel_box().child(text.clone())),
                Some(Notice::Bad(text)) => page.child(banner(text.clone())),
                _ => page,
            };
            page = page
                .children(self.lights(config, cx))
                .child(self.finder(config, cx))
                .child(self.manual(cx));
        }
        page.track_focus(&self.focus).on_key_down(cx.listener(
            |view, event: &gpui::KeyDownEvent, _, cx| {
                if view.field_key(event, cx) {
                    cx.stop_propagation();
                }
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_or_superseded_tasks_cannot_commit_a_late_result() {
        let mut requests = Requests::default();
        let pairing = requests.next();
        assert!(requests.current(pairing));
        requests.next();
        assert!(!requests.current(pairing));
        let next = requests.next();
        assert!(requests.current(next));
        assert!(!requests.current(pairing));
    }

    #[test]
    fn only_a_failed_write_shows_a_save_error() {
        let error = || io::Error::from(io::ErrorKind::PermissionDenied);
        assert!(matches!(
            Notice::from(Failure::Read(error())),
            Notice::Read(_)
        ));
        assert!(
            matches!(Notice::from(Failure::Write(error())),Notice::Bad(text) if text == t!("network.write_denied"))
        );
        assert_ne!(read_error(&error(), Err(error())), t!("network.not_saved"));
    }

    #[test]
    fn the_form_starts_with_working_values_and_names_the_wrong_field() {
        let form = Form::default();
        assert!(form.setup(None).is_ok());
        let wrong = |change: fn(&mut Form)| {
            let mut form = Form::default();
            change(&mut form);
            form.setup(None).unwrap_err()
        };
        assert_eq!(wrong(|f| f.universe = "x".into()), Wrong::Universe);
        assert_eq!(wrong(|f| f.channel = "0".into()), Wrong::Channel);
        assert_eq!(wrong(|f| f.leds = "-5".into()), Wrong::Leds);
        assert_eq!(wrong(|f| f.priority = "300".into()), Wrong::Priority);
    }
}
