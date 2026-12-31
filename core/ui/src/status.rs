//! Stan akumulatorów ze wszystkich marek i to, co z niego wynika: pasek okna,
//! ikony obok zegara, powiadomienia i praca po zamknięciu okna.

pub(crate) mod fresh;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::{
    DeviceKind, Integration, Inventory, Navigation, Report, device_panel::Device, remote, toast,
};
use gpui::{App, SharedString};
use ngine_core::{
    alerts::{Light, Notice, Preferences, Seen, Trigger, Watcher},
    api::Event,
    device::Battery,
    startup::Startup,
    t,
};

/// Baterie zmieniają się powoli, a nowe urządzenie budzi odczyt od razu.
const ROUND: u32 = 12;
const STEP: Duration = Duration::from_secs(5);

#[cfg(target_os = "linux")]
pub(crate) const STARTUP: Startup = Startup::new("NGineHub", "nginehub", "");
#[cfg(windows)]
pub(crate) const STARTUP: Startup = Startup::new("NGineHub", "nginehub.exe", " --tray");

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub kind: DeviceKind,
    pub name: String,
    pub instance: String,
    pub battery: Battery,
}

/// Odczyt baterii marki. Pierwsza część działa w wątku okna i nie czeka na
/// sprzęt, a zwrócona funkcja rozmawia z nim w tle.
pub type Collect = Box<dyn FnOnce() -> Box<dyn Iterator<Item = Reading>> + Send>;

/// Pyta urządzenia przez wspólny `Connection`. Sprzęt na kablu nie ma baterii,
/// więc po każdej takiej odpowiedzi pytamy go dwa razy rzadziej, najdalej co
/// osiem minut. Tak samo milczy mysz, która śpi.
pub fn ask(devices: Vec<Device>) -> Box<dyn Iterator<Item = Reading>> {
    static SILENT: LazyLock<Mutex<HashMap<String, (u32, u32)>>> = LazyLock::new(Mutex::default);
    let turn = |instance: &str| {
        let mut silent = SILENT.lock().unwrap_or_else(|e| e.into_inner());
        match silent.get_mut(instance) {
            Some((_, wait)) if *wait > 0 => {
                *wait -= 1;
                false
            }
            _ => true,
        }
    };
    Box::new(
        devices
            .into_iter()
            .filter(move |device| can_have_battery(device.kind) && turn(&device.instance))
            .filter_map(|device| {
                let battery = device.connection.as_ref()?.battery().ok().flatten();
                let mut silent = SILENT.lock().unwrap_or_else(|e| e.into_inner());
                let Some(battery) = battery else {
                    let (misses, wait) = silent.entry(device.instance).or_default();
                    *misses = (*misses + 1).min(3);
                    *wait = (1 << *misses) - 1;
                    return None;
                };
                silent.remove(&device.instance);
                Some(Reading {
                    kind: device.kind,
                    name: device.name,
                    instance: device.instance,
                    battery,
                })
            }),
    )
}

fn can_have_battery(kind: DeviceKind) -> bool {
    use DeviceKind::{Gamepad, Headset, Keyboard, Mouse};
    matches!(kind, Gamepad | Headset | Keyboard | Mouse)
}

#[derive(Default)]
pub(crate) struct Status {
    shared: ngine_core::telemetry::Batteries,
    readings: Vec<(&'static Integration, Reading)>,
    history: fresh::History,
    pub preferences: Preferences,
    /// Pliku nie dało się odczytać, więc go nie nadpisujemy.
    pub broken: bool,
    watcher: Watcher,
    #[cfg(windows)]
    icons: Option<system_tray::Icons>,
    /// Podgląd i samodzielne panele niczego nie pokazują poza swoim oknem
    /// i nie zapisują ustawień.
    pub(crate) outside: bool,
    #[cfg(windows)]
    pub(crate) module_host: bool,
}
impl gpui::Global for Status {}

pub(crate) fn key(entry: &Integration, instance: Option<&str>) -> String {
    format!("{}-{}", entry.id, instance.unwrap_or_default())
}

/// Bateria gotowa do pokazania.
#[derive(Clone)]
pub(crate) struct Shown {
    pub key: String,
    pub name: String,
    pub kind: DeviceKind,
    pub battery: Battery,
}

impl Shown {
    pub fn text(&self) -> String {
        let percent = self.battery.percent;
        if self.battery.charging == Some(true) {
            t!("alerts.charging", self.name, percent)
        } else {
            t!("alerts.level", self.name, percent)
        }
    }
}

pub(crate) fn battery_sources(cx: &App) -> Vec<String> {
    cx.global::<Status>().history.lines()
}

#[cfg(windows)]
pub(crate) fn power(cx: &App) -> Vec<crate::osd::Power> {
    cx.try_global::<Status>()
        .map(|s| s.history.power())
        .unwrap_or_default()
}

pub(crate) fn battery(provider: &str, instance: &str, cx: &App) -> Option<Battery> {
    let (_, reading) = cx
        .try_global::<Status>()?
        .readings
        .iter()
        .find(|(entry, reading)| entry.id == provider && reading.instance == instance)?;
    Some(reading.battery)
}

pub(crate) fn shown(cx: &App) -> Vec<Shown> {
    let Some(status) = cx.try_global::<Status>() else {
        return Vec::new();
    };
    let readings = status.readings.iter();
    readings
        .map(|(entry, reading)| Shown {
            key: key(entry, Some(&reading.instance)),
            name: reading.name.clone(),
            kind: reading.kind,
            battery: reading.battery,
        })
        .collect()
}

/// Wpis z listy urządzeń, żeby kliknięcie baterii otworzyło jego stronę.
pub(crate) fn report(key_wanted: &str, cx: &App) -> Option<Report> {
    let mut reports = cx.try_global::<Inventory>()?.reports.iter();
    reports
        .find(|report| key(report.entry, report.device.instance.as_deref()) == key_wanted)
        .cloned()
}

/// Wszystko, dla czego można ustawić powiadomienie.
pub(crate) fn seen(cx: &App) -> Vec<Seen> {
    let reports = cx
        .try_global::<Inventory>()
        .map_or(&[][..], |inventory| &inventory.reports);
    let mut all: Vec<Seen> = reports
        .iter()
        .map(|report| Seen {
            key: key(report.entry, report.device.instance.as_deref()),
            name: report.device.name.clone(),
            battery: None,
        })
        .collect();
    if let Some(status) = cx.try_global::<Status>() {
        for observation in status.history.present() {
            match all.iter_mut().find(|row| row.key == observation.key) {
                Some(row) => row.battery = observation.battery,
                None => all.push(observation),
            }
        }
    }
    all
}

// Keep the mailbox across rounds. A deadline limits UI latency, not how long
// a slow brand has to return data. Each owner has at most one running reader.
type Mail = (&'static str, u64, Option<fresh::Observation>);
struct Polls {
    pending: HashSet<&'static str>,
    send: std::sync::mpsc::Sender<Mail>,
    recv: std::sync::mpsc::Receiver<Mail>,
}
impl Polls {
    fn new() -> Self {
        let (send, recv) = std::sync::mpsc::channel();
        Self {
            pending: HashSet::new(),
            send,
            recv,
        }
    }
    fn submit(
        &mut self,
        id: &'static str,
        generation: u64,
        work: impl FnOnce(&mut dyn FnMut(fresh::Observation)) + Send + 'static,
    ) {
        if !self.pending.insert(id) {
            return;
        }
        let tx = self.send.clone();
        if std::thread::Builder::new()
            .name(format!("Battery {id}"))
            .spawn(move || {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    work(&mut |item| {
                        let _ = tx.send((id, generation, Some(item)));
                    })
                }));
                let _ = tx.send((id, generation, None));
            })
            .is_err()
        {
            self.pending.remove(id);
        }
    }
    fn drain(&mut self, generation: u64, items: &mut Vec<fresh::Observation>) {
        while let Ok((id, at, item)) = self.recv.try_recv() {
            match item {
                None => {
                    self.pending.remove(id);
                }
                Some(item) if at == generation => items.push(item),
                Some(_) => {}
            }
        }
    }
}

#[cfg(windows)]
#[test]
fn a_late_worker_survives_the_deadline_and_cannot_repopulate_a_removed_device() {
    let mut polls = Polls::new();
    polls.pending.insert("late");
    let mut items = Vec::new();
    polls.drain(10, &mut items);
    assert!(items.is_empty());
    let now = Instant::now();
    for generation in [9, 10] {
        let value = fresh::Observation::native(
            &crate::extensions::INTEGRATION,
            Reading {
                kind: DeviceKind::Mouse,
                name: "late".into(),
                instance: "one".into(),
                battery: Battery {
                    percent: 0,
                    charging: None,
                },
            },
            now + Duration::from_secs(9),
        );
        polls.send.send(("late", generation, Some(value))).unwrap();
    }
    polls.send.send(("late", 10, None)).unwrap();
    polls.drain(10, &mut items);
    assert_eq!(items.len(), 1);
    assert!(polls.pending.is_empty());
    let mut history = fresh::History::default();
    let data = history.choose(items, &[], now + Duration::from_secs(68));
    assert_eq!(data[0].1.battery.percent, 0);
}

pub(crate) fn monitor(
    integrations: &'static [Integration],
    nav: Navigation,
    isolated: bool,
    _module_host: bool,
    cx: &mut App,
) {
    let hub = crate::in_hub(cx);
    let preferences = if isolated {
        Ok(Preferences::default())
    } else {
        Preferences::load()
    };
    ngine_core::openrgb::usb::set_enabled(preferences.as_ref().is_ok_and(|p| p.rgbngine));
    cx.set_global(Status {
        broken: preferences.is_err(),
        preferences: preferences.unwrap_or_default(),
        outside: hub && !isolated,
        #[cfg(windows)]
        module_host: _module_host,
        ..Default::default()
    });
    #[cfg(windows)]
    system_tray::apply(cx);
    let mut polls = Polls::new();
    cx.spawn(async move |cx| {
        loop {
            let (scanned, generation) = cx.update(|cx| {
                let inventory = cx.global::<Inventory>();
                (inventory.scanned, inventory.generation)
            });
            if !scanned {
                cx.background_executor().timer(STEP / 20).await;
                continue;
            }
            let questions = cx.update(|cx| {
                let entries = integrations
                    .iter()
                    .filter(|entry| crate::login::allows(entry.id))
                    .filter(|entry| {
                        let inventory = cx.global::<Inventory>();
                        inventory
                            .reports
                            .iter()
                            .any(|report| report.entry.id == entry.id)
                    });
                let resident = cx.global::<Status>().preferences.background;
                #[cfg(windows)]
                let resident = resident || cx.global::<Status>().module_host;
                let mut questions = Vec::new();
                for entry in entries {
                    let Some(batteries) = entry.batteries else {
                        continue;
                    };
                    // Marka bez silnika czyta baterię w tym procesie i dodaje własną
                    // ikonę. Bez zgody na pracę w tle czeka na otwarcie jej strony.
                    if hub && resident && entry.background.is_some() {
                        nav.start(entry.id);
                    }
                    questions.push((entry, batteries(cx)));
                }
                questions
            });
            let started = Instant::now();
            for (entry, collect) in questions {
                polls.submit(entry.id, generation, move |emit| {
                    for reading in collect() {
                        emit(fresh::Observation::native(entry, reading, Instant::now()));
                    }
                });
            }
            #[cfg(windows)]
            if hub && !isolated && !cfg!(test) {
                polls.submit("windows-usb", generation, |emit| {
                    crate::windows_devices::battery::collect(false)
                        .into_iter()
                        .for_each(emit);
                });
                if cx.update(|cx| cx.global::<Status>().preferences.bluetooth_battery) {
                    polls.submit("windows-ble", generation, |emit| {
                        crate::windows_devices::battery::collect(true)
                            .into_iter()
                            .for_each(emit);
                    });
                }
            }
            let mut items = Vec::new();
            loop {
                polls.drain(generation, &mut items);
                if polls.pending.is_empty() || started.elapsed() >= Duration::from_secs(8) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            cx.update(|cx| publish(generation, items.clone(), &polls.pending, &nav, cx));
            for _ in 0..ROUND {
                cx.background_executor().timer(STEP).await;
                if cx.update(|cx| cx.global::<Inventory>().generation) != generation {
                    break;
                }
                // A slow owner need not wait a full minute to contribute.
                let pending = polls.pending.len();
                if pending > 0 {
                    let before = items.len();
                    polls.drain(generation, &mut items);
                    if before != items.len() || pending != polls.pending.len() {
                        cx.update(|cx| {
                            publish(generation, items.clone(), &polls.pending, &nav, cx)
                        });
                    }
                }
            }
        }
    })
    .detach();
}

fn publish(
    generation: u64,
    items: Vec<fresh::Observation>,
    waiting: &HashSet<&'static str>,
    nav: &Navigation,
    cx: &mut App,
) {
    #[cfg(windows)]
    let items = {
        let mut items = items;
        if !cx.global::<Status>().preferences.bluetooth_battery {
            items.retain(|r| !r.bluetooth());
        }
        items
    };
    let inventory = cx.global::<Inventory>();
    if generation != inventory.generation {
        return;
    }
    let reports = inventory.reports.clone();
    let status = cx.global_mut::<Status>();
    let before = status.history.state();
    let readings = status
        .history
        .select(items, &reports, Instant::now(), waiting);
    let changed = !same(&status.readings, &readings) || before != status.history.state();
    status.shared.update(
        readings
            .iter()
            .map(|(entry, reading)| (key(entry, Some(&reading.instance)), reading.battery)),
    );
    status.readings = readings;
    #[cfg(windows)]
    crate::osd::battery_update(cx);
    notify(nav, cx);
    if changed {
        #[cfg(windows)]
        system_tray::apply(cx);
        cx.refresh_windows();
    }
}
fn same(
    one: &[(&'static Integration, Reading)],
    other: &[(&'static Integration, Reading)],
) -> bool {
    let ids = |all: &[(&'static Integration, Reading)]| -> Vec<(&str, Reading)> {
        all.iter()
            .map(|(entry, reading)| (entry.id, reading.clone()))
            .collect()
    };
    ids(one) == ids(other)
}

fn notify(nav: &Navigation, cx: &mut App) {
    let seen = seen(cx);
    let status = cx.global_mut::<Status>();
    if !status.outside {
        return;
    }
    let rules = status.preferences.rules.clone();
    let notices = status.watcher.step(&rules, Instant::now(), &seen);
    for notice in notices {
        perform(&notice, nav, cx);
    }
}

/// Wszystko, co reguła ma zrobić: powiadomienie i zmiana świateł.
fn perform(notice: &Notice, nav: &Navigation, cx: &mut App) {
    if notice.rule.notify {
        ngine_core::screen::notify(&describe(notice));
        show(notice, nav, cx);
    }
    rule_lighting(
        notice.rule.light,
        notice.rule.light_seconds,
        notice.rule.id,
        cx,
    );
}

pub(crate) fn rule_lighting(light: Light, seconds: u16, rule: u32, cx: &mut App) {
    if light != Light::Keep && remote::defer_rule(light, seconds, rule, cx) {
        return;
    }
    let changed = match light {
        Light::Keep => return,
        Light::Off => remote::change_rgb(seconds, cx, |profile| profile.enabled = false),
        Light::Scene(id) => remote::use_scene(id, seconds, cx),
    };
    if changed.is_err() {
        ngine_core::trace::error("alerts", format_args!("rule {rule}: rgb not changed"));
    }
}

/// Zdarzenie od innego programu. Zwraca liczbę reguł, które zadziałały.
pub(crate) fn program_event(program: &str, event: &Event, cx: &mut App) -> usize {
    let status = cx.global::<Status>();
    if !status.outside {
        return 0;
    }
    let rules = status.preferences.rules.iter();
    let heard: Vec<_> = rules
        .filter(|rule| rule.hears(program, &event.event))
        .cloned()
        .collect();
    let nav = cx.global::<Navigation>().clone();
    let title = event.title.trim();
    for rule in &heard {
        let notice = Notice {
            rule: rule.clone(),
            key: String::new(),
            name: if title.is_empty() { program } else { title }.to_owned(),
            battery: None,
            text: event.text.trim().to_owned(),
        };
        perform(&notice, &nav, cx);
    }
    heard.len()
}

/// Treść zdarzenia, gdy użytkownik nie wpisał własnej.
fn describe(notice: &Notice) -> String {
    let percent = notice.battery.map_or(0, |battery| battery.percent);
    let own = notice.rule.text.trim();
    if !own.is_empty() {
        return own.to_owned();
    }
    match notice.rule.trigger {
        Trigger::BatteryBelow(_) => t!("alerts.says.below", percent),
        Trigger::BatteryAbove(_) => t!("alerts.says.above", percent),
        Trigger::ChargingStarted => t!("alerts.says.charging").into(),
        Trigger::ChargingStopped => t!("alerts.says.unplugged").into(),
        Trigger::Connected => t!("alerts.says.connected").into(),
        Trigger::Disconnected => t!("alerts.says.disconnected").into(),
        Trigger::Program if !notice.text.is_empty() => notice.text.clone(),
        Trigger::Program => t!("alerts.says.program", notice.rule.event.trim()),
    }
}

/// `false`, gdy nie udało się wysłać powiadomienia.
pub(crate) fn show(notice: &Notice, nav: &Navigation, cx: &App) -> bool {
    let (nav, page) = (nav.clone(), report(&notice.key, cx));
    let open = move || match &page {
        Some(report) => nav.manage(report),
        None => nav.home(),
    };
    toast::show(&notice.name, &describe(notice), notice.rule.sound, open)
        .inspect_err(|error| ngine_core::trace::error("toast", error))
        .is_ok()
}

/// Zmienia ustawienia, zapisuje je i od razu stosuje.
pub(crate) fn edit(cx: &mut App, change: impl FnOnce(&mut Preferences)) -> bool {
    let status = cx.global_mut::<Status>();
    if status.broken {
        return false;
    }
    let mut preferences = status.preferences.clone();
    change(&mut preferences);
    if status.outside && preferences.save().is_err() {
        return false;
    }
    status.preferences = preferences;
    #[cfg(windows)]
    system_tray::apply(cx);
    cx.refresh_windows();
    true
}

#[cfg(windows)]
mod system_tray;

#[cfg(windows)]
pub(crate) fn refresh_tray(cx: &mut App) {
    if cx.has_global::<Status>() {
        system_tray::apply(cx);
    }
}

/// Nazwa wyzwalacza na liście i w tytule reguły.
pub(crate) fn title(trigger: Trigger) -> SharedString {
    match trigger {
        Trigger::BatteryBelow(percent) => t!("alerts.title.below", percent).into(),
        Trigger::BatteryAbove(percent) => t!("alerts.title.above", percent).into(),
        Trigger::ChargingStarted => t!("alerts.title.charging").into(),
        Trigger::ChargingStopped => t!("alerts.title.unplugged").into(),
        Trigger::Connected => t!("alerts.title.connected").into(),
        Trigger::Disconnected => t!("alerts.title.disconnected").into(),
        Trigger::Program => t!("alerts.title.program").into(),
    }
}

/// Połączenie, które tylko udaje sprzęt, wystarcza do sprawdzenia przerw.
#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::{Connection, Error, Origin, Settings, Storage};
    use std::sync::{
        Arc,
        atomic::{AtomicU32, Ordering::Relaxed},
    };

    struct Fake(Option<u8>, AtomicU32);

    impl Connection for Fake {
        fn read(&self) -> Result<Settings, Error> {
            self.1.fetch_add(1, Relaxed);
            let mut settings = Settings::new(Storage::Device, Origin::Device);
            settings.battery_percent = self.0;
            Ok(settings)
        }

        fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
            unreachable!("odczyt baterii niczego nie zapisuje")
        }
    }

    fn rounds(name: &str, percent: Option<u8>, kind: DeviceKind) -> u32 {
        let fake = Arc::new(Fake(percent, AtomicU32::new(0)));
        for _ in 0..32 {
            let found = ask(vec![Device {
                kind,
                name: name.into(),
                instance: name.into(),
                connection: Some(fake.clone()),
                lights: None,
                note: String::new(),
            }]);
            let shown = percent.filter(|_| can_have_battery(kind));
            assert_eq!(found.into_iter().next().map(|r| r.battery.percent), shown);
        }
        fake.1.load(Relaxed)
    }

    #[test]
    fn wired_devices_are_asked_less_and_less_often() {
        assert_eq!(rounds("status-wireless", Some(40), DeviceKind::Mouse), 32);
        assert_eq!(rounds("status-pad", Some(40), DeviceKind::Gamepad), 32);
        assert!(rounds("status-wired", None, DeviceKind::Keyboard) <= 6);
        assert_eq!(rounds("status-card", None, DeviceKind::Gpu), 0);
    }
}
