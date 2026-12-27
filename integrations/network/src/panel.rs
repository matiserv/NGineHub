//! Strona lamp: lista dodanych, szukanie w sieci, dodawanie po adresie
//! i łączenie z urządzeniami, które chcą zgody.

use std::{
    io,
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, AnyView, App, Context, Entity, IntoElement, Render, Window, div, prelude::*,
};
use ngine_core::t;
use ngine_ui::{
    Inventory,
    device_panel::{self, Editor},
    field::{FieldEditor, text_field},
    icons::Icon,
    selected_device,
    widgets::*,
};

use crate::{
    INTEGRATION,
    config::{self, Bridge, Config, Kind, Light, tidy_name},
    connected, e131, govee, hue, nanoleaf, net,
    search::{self, Area, Found, Results, is_new, with_segments},
    summary,
    trouble::{self, Trouble, Troubles},
    wled,
};

/// Tyle czasu ma użytkownik, żeby podejść do lampy i nacisnąć przycisk.
const PATIENCE: Duration = Duration::from_secs(60);
const AGAIN: Duration = Duration::from_millis(1500);
/// Tak często strona sprawdza, co wątki w tle wiedzą o lampach.
const LOOK: Duration = Duration::from_secs(3);

pub fn mount(tab: Option<&str>, cx: &mut App) -> AnyView {
    let chosen = selected_device(cx).map(str::to_owned);
    let manager = cx.new(Manager::new);
    let editor = Editor {
        id: "network-lights",
        title: t!("network.tab"),
        icon: Icon::Gear,
        kinds: &[],
        joins: None,
        view: manager.clone().into(),
    };
    let device = device_panel::mount_with(&INTEGRATION, connected, tab, vec![editor], cx);
    cx.new(|cx| {
        cx.observe(&manager, |_, _, cx| cx.notify()).detach();
        Page {
            device,
            manager,
            chosen,
        }
    })
    .into()
}

/// Bez dodanej lampy zwykła strona prosiłaby o podłączenie urządzenia kablem.
struct Page {
    device: AnyView,
    manager: Entity<Manager>,
    /// Lampa, dla której otwarto stronę. Można ją na tej stronie usunąć.
    chosen: Option<String>,
}

impl Render for Page {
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
            .child(heading(INTEGRATION.name, t!("network.summary")))
            .child(self.manager.clone());
        device_page("network-empty", page)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Manual {
    Wled,
    Govee,
    Nanoleaf,
    E131,
}

/// Pola formularza trzymają tekst, bo w trakcie pisania liczba bywa pusta.
struct Form {
    kind: Manual,
    address: String,
    everyone: bool,
    universe: String,
    channel: String,
    leds: String,
    priority: String,
    order: e131::Order,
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
            order: e131::Order::default(),
        }
    }
}

struct Edit {
    id: String,
    name: String,
    /// Tylko Govee.
    segments: Option<String>,
}

/// Urządzenie, które czeka na zgodę człowieka.
#[derive(Clone)]
enum Partner {
    Panels(SocketAddr),
    Bridge(hue::Found),
}

enum Attempt {
    Waiting,
    Done(Config),
    Failed(String),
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
}

struct Manager {
    controls: Controls<Self>,
    config: io::Result<Config>,
    results: Option<Results>,
    task: Task,
    /// Wynik przerwanej pracy ma stary numer i nikogo już nie obchodzi.
    turn: u64,
    notice: Option<Notice>,
    troubles: Troubles,
    form: Form,
    edit: Option<Edit>,
    removing: Option<String>,
}

impl std::ops::Deref for Manager {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}

impl std::ops::DerefMut for Manager {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

fn not_saved() -> Notice {
    Notice::Bad(t!("network.not_saved").into())
}

impl Manager {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                let updated = view.update(cx, |view: &mut Self, cx| {
                    let now = trouble::all();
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
        Self {
            controls: Controls::new(cx),
            config: config::load(),
            results: None,
            task: Task::Idle,
            turn: 0,
            notice: None,
            troubles: trouble::all(),
            form: Form::default(),
            edit: None,
            removing: None,
        }
    }

    fn is_idle(&self) -> bool {
        matches!(self.task, Task::Idle)
    }

    /// Po każdej zmianie listy hub skanuje sprzęt od nowa, a strona urządzenia
    /// czyta układ diod.
    fn accept(&mut self, saved: io::Result<Config>, cx: &mut Context<Self>) -> bool {
        match saved {
            Ok(config) => {
                self.config = Ok(config);
                Inventory::refresh(cx);
                cx.defer(device_panel::reload);
                true
            }
            Err(_) => {
                self.notice = Some(not_saved());
                false
            }
        }
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Config)) -> bool {
        self.notice = None;
        self.accept(config::change(change), cx)
    }

    fn add(&mut self, light: Light, cx: &mut Context<Self>) {
        let name = light.name.clone();
        let mut conflict = false;
        if self.change(cx, |config| {
            conflict = config.conflict(&light);
            if !conflict {
                config.add(light);
            }
        }) {
            if conflict {
                self.notice = Some(Notice::Bad(t!("network.wrong.conflict").into()));
                return;
            }
            self.notice = Some(Notice::Good(t!("network.added", name)));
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
        self.turn += 1;
        self.task = task;
        self.notice = None;
        let turn = self.turn;
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move { work() }).await;
            let _ = view.update(cx, |view, cx| {
                if view.turn == turn {
                    view.task = Task::Idle;
                    done(view, result, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn stop(&mut self) {
        self.turn += 1;
        self.task = Task::Idle;
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let run = || search::run().and_then(|results| Ok((results, config::load()?)));
        self.work(Task::Searching, cx, run, |view, found, cx| match found {
            Ok((results, config)) => {
                view.results = Some(results);
                view.troubles = trouble::all();
                view.accept(Ok(config), cx);
            }
            Err(_) => view.notice = Some(not_saved()),
        });
    }

    /// Pyta co półtorej sekundy, aż użytkownik naciśnie przycisk.
    fn pair(&mut self, partner: Partner, cx: &mut Context<Self>) {
        self.turn += 1;
        self.task = Task::Pairing(partner.clone());
        self.notice = None;
        let turn = self.turn;
        cx.spawn(async move |view, cx| {
            let until = Instant::now() + PATIENCE;
            loop {
                let asked = partner.clone();
                let attempt = cx.background_spawn(async move { asked.attempt() }).await;
                let is_late = Instant::now() >= until;
                let goes_on = view.update(cx, |view, cx| {
                    if view.turn != turn {
                        return false;
                    }
                    let wait = matches!(attempt, Attempt::Waiting) && !is_late;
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

    fn paired(&mut self, attempt: Attempt, cx: &mut Context<Self>) {
        let was_bridge = matches!(self.task, Task::Pairing(Partner::Bridge(_)));
        self.task = Task::Idle;
        match attempt {
            Attempt::Waiting => {
                self.notice = Some(Notice::Bad(t!("network.pair.late").into()));
            }
            Attempt::Failed(text) => self.notice = Some(Notice::Bad(text)),
            Attempt::Done(config) => {
                self.accept(Ok(config.clone()), cx);
                if was_bridge {
                    self.load_areas(config, cx);
                } else {
                    self.notice = Some(Notice::Good(t!("network.pair.panels_done").into()));
                }
            }
        }
    }

    fn load_areas(&mut self, config: Config, cx: &mut Context<Self>) {
        let read = move || search::areas(&config);
        self.work(Task::Searching, cx, read, |view, (areas, locked), _| {
            view.troubles = trouble::all();
            view.notice = Some(if areas.is_empty() {
                Notice::Bad(t!("network.hue.no_areas").into())
            } else {
                Notice::Good(t!("network.hue.done").into())
            });
            let results = view.results.get_or_insert_default();
            results.areas = areas;
            results.locked = locked;
        });
    }

    fn add_manually(&mut self, cx: &mut Context<Self>) {
        let form = &self.form;
        let kind = form.kind;
        if kind == Manual::E131 && form.everyone {
            return self.add_e131(None, cx);
        }
        let typed = form.address.clone();
        if typed.trim().is_empty() {
            self.notice = Some(Notice::Bad(t!("network.wrong.address").into()));
            return;
        }
        // Nazwę zamienia na adres system, a to też może trwać.
        let find = move || {
            let address = net::resolve(&typed).ok_or(io::ErrorKind::NotFound)?;
            let light = match kind {
                Manual::Wled => Some(wled::identify(address)?),
                Manual::Govee => Some(govee::identify(address)?),
                Manual::Nanoleaf | Manual::E131 => None,
            };
            Ok((address, light))
        };
        self.work(
            Task::Adding,
            cx,
            find,
            move |view, found: io::Result<_>, cx| match found {
                Ok((_, Some(light))) => view.add(light, cx),
                Ok((address, None)) if kind == Manual::Nanoleaf => {
                    view.pair(Partner::Panels(nanoleaf::host(address)), cx);
                }
                Ok((address, None)) => view.add_e131(Some(address), cx),
                Err(error) => view.notice = Some(Notice::Bad(silence(kind, &error))),
            },
        );
    }

    fn add_e131(&mut self, address: Option<IpAddr>, cx: &mut Context<Self>) {
        let light = match self.form.setup(address) {
            Ok(setup) => Light {
                id: setup.id(),
                name: format!("E1.31, {}", t!("network.universe_number", setup.universe)),
                kind: Kind::E131(setup),
            },
            Err(wrong) => {
                self.notice = Some(Notice::Bad(explain(wrong).into()));
                return;
            }
        };
        let is_ready = self.config.as_ref().is_ok_and(|c| c.sender.is_some());
        if !is_ready {
            let Ok(sender) = e131::new_sender() else {
                self.notice = Some(not_saved());
                return;
            };
            if !self.change(cx, |config| config.sender = Some(sender)) {
                return;
            }
        }
        self.add(light, cx);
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
        let saved = self.change(cx, |config| {
            for light in config.lights.iter_mut().filter(|light| light.id == id) {
                light.name = tidy_name(&name, &light.name);
                if let Some(count) = segments {
                    *light = with_segments(light.clone(), count);
                }
            }
        });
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
                .child(hint(summary(light))),
        );
        let buttons = if self.removing.as_ref() == Some(id) {
            let removed = id.clone();
            row()
                .gap_2()
                .child(button(
                    format!("{id}-remove-yes"),
                    t!("network.remove_yes"),
                    true,
                    cx,
                    move |view: &mut Self, cx| {
                        view.removing = None;
                        view.change(cx, |config| config.remove(&removed));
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
                            segments: match edit.kind {
                                Kind::Govee { segments, .. } => Some(segments.to_string()),
                                _ => None,
                            },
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
                config
                    .conflict(light)
                    .then(|| warning(t!("network.wrong.conflict"))),
            )
            .children(trouble.map(|trouble| warning(trouble.advice())))
            .children(again.map(|again| row().child(again)))
    }

    /// Z kim połączyć się jeszcze raz, żeby ta lampa znów działała.
    fn partner(&self, light: &Light, config: &Config) -> Option<Partner> {
        match &light.kind {
            Kind::Nanoleaf { address, .. } => Some(Partner::Panels(*address)),
            Kind::Hue { bridge, .. } => self.known_bridge(config.bridge(bridge)?),
            _ => None,
        }
    }

    /// Mostek z listy. Adres z ostatniego szukania jest nowszy niż zapisany.
    fn known_bridge(&self, bridge: &Bridge) -> Option<Partner> {
        let mut found = self.results.iter().flat_map(|results| &results.found);
        let found = found.find_map(|one| match one {
            Found::Bridge(one) if one.id == bridge.id => Some(one.address),
            _ => None,
        });
        let saved = || Some(search::open(bridge).ok()?.address);
        Some(Partner::Bridge(hue::Found {
            id: bridge.id.clone(),
            name: bridge.name.clone(),
            address: found.or_else(saved)?,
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
            .child(buttons)
    }

    fn finder(&self, config: &Config, cx: &mut Context<Self>) -> gpui::Div {
        let mut finder = card(t!("network.add")).child(hint(t!("network.before")));
        finder = match &self.task {
            Task::Searching => finder.child(t!("network.searching")),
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
        results: &Results,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let found = results.found.iter().filter(|found| is_new(found, config));
        let mut rows: Vec<AnyElement> = found
            .enumerate()
            .map(|(n, found)| self.offer(n, found, cx).into_any_element())
            .collect();
        let areas = results.areas.iter().map(|area| (area, area.light()));
        let areas = areas.filter(|(_, light)| config.light(&light.id).is_none());
        rows.extend(
            areas
                .enumerate()
                .map(|(n, (area, light))| self.area(n, area, light, config, cx).into_any_element()),
        );
        if rows.is_empty() {
            rows.push(hint(t!("network.nothing")).into_any_element());
        }
        rows.extend(self.bridges(config, results, cx));
        if results.govee_blocked {
            rows.push(warning(t!("network.govee.port")).into_any_element());
        }
        rows
    }

    fn offer(&self, n: usize, found: &Found, cx: &mut Context<Self>) -> gpui::Div {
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
                offer(light.name.clone(), summary(light), add)
            }
            Found::Panels { address, name } => {
                let partner = Partner::Panels(nanoleaf::host(*address));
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
        area: &Area,
        light: Light,
        config: &Config,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let bridge = config
            .bridge(&area.bridge)
            .map_or("Philips Hue", |bridge| &bridge.name);
        let details = format!("{bridge} · {}", summary(&light));
        // Strefa bez lamp nie ma czym świecić.
        let is_usable = area.area.channels > 0;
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
        results: &Results,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let used = |bridge: &Bridge| {
            config.lights.iter().any(
                |light| matches!(&light.kind, Kind::Hue { bridge: id, .. } if *id == bridge.id),
            )
        };
        let idle = config.bridges.iter().filter(|bridge| !used(bridge));
        idle.map(|bridge| {
            let has_areas = results.areas.iter().any(|area| area.bridge == bridge.id);
            let is_locked = results.locked.contains(&bridge.id);
            let text = if is_locked {
                Trouble::Pair.advice()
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
                    view.change(cx, |config| config.bridges.retain(|known| known.id != id));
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
        let kinds = [
            (Manual::Wled, "WLED"),
            (Manual::Govee, "Govee"),
            (Manual::Nanoleaf, "Nanoleaf"),
            (Manual::E131, "E1.31"),
        ];
        let kind = choices("network-kind", form.kind, &kinds, cx, |view, kind, _| {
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
            &e131::Order::ALL.map(|order| (order, order.label())),
            cx,
            |view, order, _| view.form.order = order,
        );
        column()
            .gap_4()
            .child(target)
            .child(numbers)
            .child(labeled(t!("network.order"), order))
    }
}

impl Form {
    fn setup(&self, address: Option<IpAddr>) -> Result<e131::Setup, e131::Wrong> {
        use e131::Wrong;
        fn number<T: std::str::FromStr>(text: &str, wrong: Wrong) -> Result<T, Wrong> {
            text.trim().parse().map_err(|_| wrong)
        }
        let setup = e131::Setup {
            address,
            universe: number(&self.universe, Wrong::Universe)?,
            channel: number(&self.channel, Wrong::Channel)?,
            leds: number(&self.leds, Wrong::Leds)?,
            order: self.order,
            priority: number(&self.priority, Wrong::Priority)?,
        };
        setup.check().map(|()| setup)
    }
}

fn explain(wrong: e131::Wrong) -> &'static str {
    match wrong {
        e131::Wrong::Universe => t!("network.wrong.universe"),
        e131::Wrong::Channel => t!("network.wrong.channel"),
        e131::Wrong::Leds => t!("network.wrong.leds"),
        e131::Wrong::Priority => t!("network.wrong.priority"),
    }
}

/// Dlaczego urządzenie nie odpowiada i co z tym zrobić.
fn silence(kind: Manual, error: &io::Error) -> String {
    let text = match (kind, error.kind()) {
        (_, io::ErrorKind::NotFound) => t!("network.wrong.address"),
        (Manual::Govee, _) if govee::is_port_taken(error) => t!("network.govee.port"),
        (Manual::Govee, _) => t!("network.govee.silent"),
        (Manual::Wled, io::ErrorKind::InvalidData) => t!("network.wled.other"),
        _ => t!("network.silent"),
    };
    text.into()
}

/// Znalezione urządzenie i jeden następny krok.
fn offer(name: String, details: String, action: impl IntoElement) -> gpui::Div {
    row()
        .justify_between()
        .gap_4()
        .child(column().min_w_0().child(name).child(hint(details)))
        .child(action)
}

impl Partner {
    /// Jedna próba. Działa poza wątkiem okna.
    fn attempt(&self) -> Attempt {
        let unreachable = || Attempt::Failed(t!("network.silent").into());
        let saved = match self {
            Self::Panels(host) => match nanoleaf::pair(*host) {
                Ok(light) => {
                    trouble::set(&light.id, None);
                    config::change(|config| config.add(light))
                }
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    return Attempt::Waiting;
                }
                Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                    return Attempt::Failed(t!("network.pair.no_panels").into());
                }
                Err(_) => return unreachable(),
            },
            Self::Bridge(found) => match hue::pair(found) {
                Ok(credentials) => search::seal(&credentials).and_then(|credentials| {
                    let bridge = Bridge {
                        id: found.id.clone(),
                        name: tidy_name(&found.name, "Hue"),
                        credentials,
                    };
                    config::change(|config| {
                        config.bridges.retain(|known| known.id != bridge.id);
                        config.bridges.push(bridge);
                    })
                }),
                Err(hue::PairError::PressButton) => return Attempt::Waiting,
                Err(hue::PairError::Unreachable) => return unreachable(),
                Err(hue::PairError::Refused) => {
                    return Attempt::Failed(t!("network.pair.refused").into());
                }
            },
        };
        saved.map_or_else(
            |_| Attempt::Failed(t!("network.not_saved").into()),
            Attempt::Done,
        )
    }
}

impl Render for Manager {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut page = column().gap_4();
        page = match &self.notice {
            Some(Notice::Good(text)) => page.child(panel_box().child(text.clone())),
            Some(Notice::Bad(text)) => page.child(banner(text.clone())),
            None => page,
        };
        page = match &self.config {
            Ok(config) => page
                .children(self.lights(config, cx))
                .child(self.finder(config, cx))
                .child(self.manual(cx)),
            Err(_) => {
                let path = config::path().unwrap_or_default();
                page.child(banner(t!("network.broken", path.display())))
                    .child(row().child(button_with(
                        "network-reload",
                        Icon::Refresh,
                        t!("network.reload"),
                        true,
                        cx,
                        |view: &mut Self, _| view.config = config::load(),
                    )))
            }
        };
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
    fn the_form_starts_with_working_values_and_names_the_wrong_field() {
        let form = Form::default();
        assert!(form.setup(None).is_ok());
        let wrong = |change: fn(&mut Form)| {
            let mut form = Form::default();
            change(&mut form);
            form.setup(None).unwrap_err()
        };
        assert_eq!(wrong(|f| f.universe = "x".into()), e131::Wrong::Universe);
        assert_eq!(wrong(|f| f.channel = "0".into()), e131::Wrong::Channel);
        assert_eq!(wrong(|f| f.leds = "-5".into()), e131::Wrong::Leds);
        assert_eq!(wrong(|f| f.priority = "300".into()), e131::Wrong::Priority);
    }
}
