//! Order and strip lengths are keyed by physical device and connector, never by position in the UI.
use super::*;
use crate::{
    field::text_field,
    rgb_outputs::{self, Entry, Map, Port},
};
use ngine_core::{
    lights::{
        self, aliases, argb,
        channels::{Order, Settings as ChannelSettings},
        rates::{self, Rate},
    },
    openrgb::{
        Family, LedZone,
        digital::{Digital, SavedLengths},
        razer_strip::{self, Lengths},
    },
    pacing,
};
use std::{collections::BTreeMap, time::Duration};

mod argb_panel;
mod controls;
#[cfg(windows)]
pub(crate) mod remote;
mod save;
use save::Stage;
const PAGE: usize = 12;

#[derive(Default)]
pub(super) struct Panel {
    rates: RatePanel,
    orders: Option<ChannelSettings>,
    entries: BTreeMap<String, Entry>,
    names: BTreeMap<String, aliases::Names>,
    lengths: BTreeMap<String, LengthsEditor>,
    parked: BTreeMap<String, LengthsEditor>,
    pages: BTreeMap<String, usize>,
    duplicate: bool,
    expanded: std::collections::BTreeSet<(String, String)>,
    stage: BTreeMap<String, Stage>,
    external: std::collections::BTreeSet<String>,
    tuning: BTreeMap<String, argb_panel::Draft>,
}

type RateWrite = (String, Rate);

/// Jeden odbiorca dla całego okna. Wybory zapisują się w kolejności kliknięć,
/// także jeśli pomiędzy nimi nastąpiło odświeżenie listy urządzeń.
#[derive(Default)]
struct RatePanel {
    snapshot: std::sync::Arc<rates::Settings>,
    send: Option<async_channel::Sender<Option<RateWrite>>>,
    reading: bool,
    pending: std::collections::VecDeque<RateWrite>,
    failed: std::collections::BTreeSet<String>,
}

impl RatePanel {
    fn rate(&self, key: &str) -> Rate {
        self.pending
            .iter()
            .rev()
            .find(|(device, _)| device == key)
            .map_or_else(|| self.snapshot.rate(key), |(_, rate)| *rate)
    }

    fn request(&mut self, write: Option<RateWrite>) {
        if write.is_none() && self.reading {
            return;
        }
        let accepted = self
            .send
            .as_ref()
            .is_some_and(|sender| sender.try_send(write.clone()).is_ok());
        match write {
            Some(write) if accepted => self.pending.push_back(write),
            Some((key, _)) => {
                self.failed.insert(key);
            }
            None => self.reading = accepted,
        }
    }

    fn finish(
        &mut self,
        snapshot: std::sync::Arc<rates::Settings>,
        result: Option<(String, bool)>,
    ) {
        self.snapshot = snapshot;
        if let Some((device, ok)) = result {
            self.pending.pop_front();
            if ok {
                self.failed.remove(&device);
            } else {
                self.failed.insert(device);
            }
        } else {
            self.reading = false;
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Target {
    Digital(Family, u64, Digital, SavedLengths),
    Razer(String, Option<Lengths>),
    Native(String, std::sync::Arc<[argb::Port]>, Vec<usize>),
}

impl Target {
    fn same_controller(&self, other: &Target) -> bool {
        match (self, other) {
            (Self::Razer(a, _), Self::Razer(b, _)) | (Self::Native(a, ..), Self::Native(b, ..)) => {
                a == b
            }
            (Self::Digital(a, _, _, s), Self::Digital(b, _, _, t)) => a == b && s.same_device(t),
            _ => false,
        }
    }
}

#[derive(Clone)]
struct Count {
    id: String,
    initial: u32,
    saved: u32,
    min: u32,
    max: u32,
    step: u32,
    draft: String,
}

impl Count {
    fn new(name: &str, saved: u32, min: u32, max: u32) -> Self {
        Self {
            id: format!("output/{name}"),
            initial: min,
            saved,
            min,
            max,
            step: 1,
            draft: saved.to_string(),
        }
    }

    fn value(&self) -> Option<u32> {
        if !self.draft.bytes().all(|n| n.is_ascii_digit()) {
            return None;
        }
        self.draft.parse::<u32>().ok().filter(|v| {
            (self.min..=self.max).contains(v) && (*v - self.min).is_multiple_of(self.step)
        })
    }

    fn adjacent(&self, up: bool) -> Option<u32> {
        let n = self.value()?;
        if up {
            n.checked_add(self.step).filter(|v| *v <= self.max)
        } else {
            n.checked_sub(self.step).filter(|v| *v >= self.min)
        }
    }

    fn intervals(&self) -> u32 {
        (self.max - self.min) / self.step
    }

    fn at(&self, fraction: f32) -> u32 {
        self.min + (fraction.clamp(0., 1.) * self.intervals() as f32).round() as u32 * self.step
    }

    fn range(&self) -> String {
        if self.step > 1 {
            t!("argb.range_step", self.min, self.max, self.step)
        } else {
            format!("{}–{} LED", self.min, self.max)
        }
    }
}

struct LengthsEditor {
    target: Target,
    fields: Vec<Count>,
    conflict: Option<Vec<u32>>,
}

impl LengthsEditor {
    fn new(target: Target, mut previous: Option<Self>) -> Self {
        if let Some(ref mut editor) = previous
            && let Target::Digital(_, old, ..) = &mut editor.target
            && let Target::Digital(_, new, ..) = &target
        {
            // A scan alone does not invalidate the draft. The device,
            // geometry and saved settings are still compared below.
            *old = *new;
        }
        if previous
            .as_ref()
            .is_some_and(|e| e.target == target && e.conflict.is_none())
        {
            return previous.unwrap();
        }
        let fields: Vec<Count> = match &target {
            Target::Native(_, ports, counts) => ports
                .iter()
                .zip(counts)
                .map(|(p, n)| Count {
                    id: p.id.clone(),
                    initial: p.default_leds as u32,
                    saved: *n as u32,
                    min: p.min as u32,
                    max: p.max as u32,
                    step: p.step.max(1) as u32,
                    draft: n.to_string(),
                })
                .collect(),
            Target::Digital(_, _, map, saved) => map
                .ports()
                .iter()
                .zip(map.defaults(saved))
                .map(|(p, initial)| Count {
                    initial,
                    ..Count::new(p.name, p.count, p.min, p.max)
                })
                .collect(),
            Target::Razer(_, saved) => razer_strip::CHANNELS
                .into_iter()
                .zip(saved.unwrap_or_default().channels)
                .zip(Lengths::default().channels)
                .map(|((name, n), initial)| Count {
                    initial: initial.into(),
                    ..Count::new(name, n.into(), 0, razer_strip::MAX_CHANNEL.into())
                })
                .collect(),
        };
        if let Some(mut old) = previous
            && old.target.same_controller(&target)
            && old.changed()
            && old
                .fields
                .iter()
                .map(|f| &f.id)
                .eq(fields.iter().map(|f| &f.id))
            && !old
                .fields
                .iter()
                .zip(&fields)
                .all(|(f, new)| f.value() == Some(new.saved))
        {
            old.conflict = (old.target != target).then(|| fields.iter().map(|f| f.saved).collect());
            return old;
        }
        Self {
            target,
            fields,
            conflict: None,
        }
    }

    fn budget(&self) -> Option<usize> {
        match &self.target {
            Target::Razer(..) => Some(razer_strip::MAX_TOTAL.into()),
            Target::Native(_, ports, _) => ports
                .iter()
                .map(|p| p.budget)
                .min()
                .filter(|v| *v != usize::MAX),
            Target::Digital(..) => None,
        }
    }

    fn total(&self) -> Option<usize> {
        self.fields.iter().try_fold(0usize, |total, field| {
            total.checked_add(field.value()? as usize)
        })
    }

    fn values(&self) -> Option<Vec<u32>> {
        let counts: Vec<u32> = self
            .fields
            .iter()
            .map(Count::value)
            .collect::<Option<_>>()?;
        if self.conflict.is_some()
            || self
                .budget()
                .is_some_and(|max| counts.iter().map(|n| *n as usize).sum::<usize>() > max)
        {
            return None;
        }
        if let Target::Native(_, ports, _) = &self.target {
            let values = ports
                .iter()
                .zip(&counts)
                .map(|(p, &n)| {
                    (
                        p.id.clone(),
                        argb::Setup {
                            length: Some(n as usize),
                            ..Default::default()
                        },
                    )
                })
                .collect();
            argb::validate(ports, &values)?;
        }
        Some(counts)
    }

    fn changed(&self) -> bool {
        self.fields.iter().any(|f| f.value() != Some(f.saved))
    }
}

fn razer(inventory: &crate::Inventory) -> Vec<(&str, &str)> {
    inventory
        .devices(crate::DeviceKind::Strip)
        .filter(|r| {
            r.entry.id == "razer"
                && r.device
                    .name
                    .split(" #")
                    .next()
                    .and_then(|s| s.strip_prefix("Razer "))
                    == Some(razer_strip::NAME)
        })
        .filter_map(|r| Some((r.device.instance.as_deref()?, r.device.name.as_str())))
        .collect()
}

fn razer_ports(counts: Lengths) -> Map {
    let mut start = 0;
    let zones = razer_strip::CHANNELS
        .into_iter()
        .zip(counts.channels)
        .map(|(name, n)| {
            let zone = LedZone {
                name: name.to_owned(),
                start,
                count: usize::from(n),
            };
            start += zone.count;
            zone
        })
        .collect::<Vec<_>>();
    Map::controller(
        Family::Razer,
        Part::Strip,
        &lights::Shape::line(Part::Strip, start),
        &zones,
    )
}

/// Częstotliwości do wyboru. Pusta lista, gdy wybór niczego nie zmienia albo
/// nie znamy granicy: urządzenie jeszcze nie świeciło od startu programu lub
/// steruje nim osobny silnik.
fn rate_choices(stats: &[pacing::Stats], key: &str) -> Vec<Rate> {
    let known = stats.iter().find(|s| s.device == key && s.shortest > 0);
    let limit = known.map(|s| Duration::from_micros(s.shortest.into()));
    let mut choices: Vec<_> = limit.into_iter().flat_map(Rate::choices).collect();
    if choices == [Rate::Auto] {
        choices.clear();
    }
    choices
}

fn rate_label(rate: Rate) -> String {
    match rate.hz() {
        Some(hz) => format!("{hz} Hz"),
        None => t!("studio.rate_auto").into(),
    }
}

// Keep protocol ownership, duplicate detection and connector geometry the
// same for the desktop draft and the authenticated mobile document.
fn discover(
    next: &mut Panel,
    previous: &mut Panel,
    entries: &[Integration],
    cx: &App,
) -> Option<&'static str> {
    let mut notice = None;
    if let Some(services) = cx.try_global::<Services>() {
        for integration in entries {
            let Some(RgbSupport::Controller(h)) = integration.rgb else {
                continue;
            };
            let Some(roster) = services.sessions.roster(h.family) else {
                continue;
            };
            if roster.session.attached() {
                next.external
                    .extend(roster.devices.iter().map(|device| device.key()));
                continue;
            }
            for device in roster.devices.iter() {
                let Some(map) = device.digital.as_ref() else {
                    continue;
                };
                let key = device.key();
                let Ok(saved) = map.snapshot() else {
                    notice = Some(t!("argb.read_failed"));
                    continue;
                };
                next.check_scan(&key, roster.sampled, map);
                if matches!(next.stage(&key), Stage::Refresh(_))
                    && let Some(previous) = previous.lengths.remove(&key)
                {
                    next.lengths.insert(key, previous);
                    continue;
                }
                let target = Target::Digital(h.family, roster.revision, map.clone(), saved);
                let editor = LengthsEditor::new(target, previous.lengths.remove(&key));
                next.lengths.insert(key, editor);
            }
        }
    }
    if let Some(inventory) = cx.try_global::<crate::Inventory>() {
        let controllers = razer(inventory);
        next.duplicate = controllers.len() > 1;
        if let [(id, name)] = controllers.as_slice() {
            let key = lights::key(Part::Strip, id);
            if !next.external.contains(&key) {
                match Lengths::load(id) {
                    Ok(saved) => {
                        let target = Target::Razer(id.to_string(), saved);
                        let editor = LengthsEditor::new(target, previous.lengths.remove(&key));
                        next.entries.insert(
                            key.clone(),
                            Entry {
                                name: name.to_string(),
                                part: Part::Strip,
                                map: razer_ports(saved.unwrap_or_default()),
                            },
                        );
                        next.lengths.insert(key, editor);
                    }
                    Err(_) => notice = Some(t!("argb.read_failed")),
                }
            }
        }
    }
    next.prepare_argb(previous);
    notice
}

impl Settings {
    pub(super) fn refresh_outputs(&mut self, cx: &mut Context<Self>) {
        if self.tab == Tab::Channels {
            self.read_channels(cx);
        }
    }

    pub(super) fn read_channels(&mut self, cx: &mut Context<Self>) {
        self.channels.lengths.append(&mut self.channels.parked);
        let mut next = Panel {
            rates: std::mem::take(&mut self.channels.rates),
            orders: ChannelSettings::load().ok(),
            entries: rgb_outputs::discovered(self.entries, cx),
            pages: std::mem::take(&mut self.channels.pages),
            expanded: std::mem::take(&mut self.channels.expanded),
            stage: std::mem::take(&mut self.channels.stage),
            ..Default::default()
        };
        self.notice = next.orders.is_none().then(|| t!("studio.channels_error"));
        if let Some(error) = discover(&mut next, &mut self.channels, self.entries, cx) {
            self.notice = Some(error);
        }
        // Keep drafts while a controller is disconnected. They are never
        // rendered or saved without a freshly discovered instance and port.
        for (key, edit) in std::mem::take(&mut self.channels.lengths) {
            if edit.changed() {
                next.parked.insert(key, edit);
            }
        }
        for (key, draft) in std::mem::take(&mut self.channels.tuning) {
            if !next.entries.contains_key(&key) && draft.changed() {
                next.tuning.insert(key, draft);
            }
        }
        next.names = next
            .entries
            .keys()
            .filter_map(|k| aliases::load(k).ok().map(|n| (k.clone(), n)))
            .collect();
        if next.rates.send.is_none() {
            let (send, requests) = async_channel::bounded::<Option<RateWrite>>(32);
            next.rates.send = Some(send);
            cx.spawn(async move |view, cx| {
                while let Ok(write) = requests.recv().await {
                    let (snapshot, result) = cx
                        .background_spawn(async move {
                            let result = write.map(|(device, rate)| {
                                let ok = rates::save(&device, rate).is_ok();
                                (device, ok)
                            });
                            (rates::current(), result)
                        })
                        .await;
                    let _ = view.update(cx, |view, cx| {
                        view.channels.rates.finish(snapshot, result);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        next.rates.request(None);
        self.channels = next;
        cx.notify();
    }

    fn order_picker(
        &self,
        key: &str,
        port: Option<&str>,
        part: Part,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let Some(settings) = &self.channels.orders else {
            return div();
        };
        let mapping = settings.mapping(part, key);
        let mut options = Vec::new();
        let current = if let Some(id) = port {
            let label = format!("{} · {}", t!("studio.inherit"), mapping.base.label());
            options.push(label.clone().into());
            mapping
                .zone(id)
                .map(|o| o.label().to_owned())
                .unwrap_or(label)
        } else {
            mapping.base.label().to_owned()
        };
        options.extend(Order::ALL.map(|o| gpui::SharedString::from(o.label())));
        let key = key.to_owned();
        let port = port.map(str::to_owned);
        let id = format!(
            "channel-order/{key}/{}",
            port.as_deref().unwrap_or("device")
        );
        let pick = select(id, "", current, options, self, cx, move |view, i, _| {
            let order = i
                .checked_sub(usize::from(port.is_some()))
                .and_then(|n| Order::ALL.get(n).copied());
            match ChannelSettings::update(&key, port.as_deref(), order) {
                Ok(updated) => {
                    view.channels.orders = Some(updated);
                    view.notice = None;
                }
                Err(_) => view.notice = Some(t!("hub.save_error")),
            }
        });
        div().flex_none().w(px(226.)).child(pick)
    }

    fn rate_picker(
        &self,
        key: &str,
        stats: &[pacing::Stats],
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let choices = rate_choices(stats, key);
        if choices.is_empty() {
            return None;
        }
        let key = key.to_owned();
        let rates = &self.channels.rates;
        let failed = rates.failed.contains(&key);
        let pick = select(
            format!("frame-rate/{key}"),
            "",
            rate_label(rates.rate(&key)),
            choices
                .iter()
                .map(|rate| rate_label(*rate).into())
                .collect(),
            self,
            cx,
            move |view, i, _| {
                if let Some(rate) = choices.get(i) {
                    view.channels.rates.request(Some((key.clone(), *rate)));
                }
            },
        );
        let label = column()
            .flex_1()
            .min_w_0()
            .child(t!("studio.rate"))
            .child(hint(t!("studio.rate_hint")))
            .when(failed, |label| label.child(warning(t!("hub.save_error"))));
        Some(
            row()
                .gap_3()
                .flex_wrap()
                .child(label)
                .child(div().flex_none().w(px(226.)).child(pick)),
        )
    }

    pub(super) fn channel_panel(&self, cx: &mut Context<Self>) -> gpui::Div {
        let data = &self.channels;
        let mut page = panel_page()
            .child(heading(t!("lights.zones_outputs"), t!("studio.desc")))
            .when_some(self.notice, |page, msg| page.child(warning(msg)));
        if data.duplicate {
            page = page.child(warning(t!("razer.strip.duplicate")));
        }
        let saved = lights::outputs::current();
        let stats = pacing::stats();
        for (i, (key, entry)) in data.entries.iter().enumerate() {
            let ports = &entry.map.ports;
            let zones = outputs::Zones {
                key,
                map: &entry.map,
                names: data.names.get(key),
                saving: self.saving_output,
                saved: &saved,
            };
            let twins = data
                .entries
                .values()
                .filter(|e| e.name == entry.name)
                .count();
            let title = if twins > 1 {
                format!(
                    "{} #{}",
                    entry.name,
                    1 + data
                        .entries
                        .values()
                        .take(i)
                        .filter(|e| e.name == entry.name)
                        .count()
                )
            } else {
                entry.name.clone()
            };
            let actions = row()
                .flex_wrap()
                .gap_2()
                .when(ports.iter().any(|p| p.count > 0), |row| {
                    let key = key.clone();
                    row.child(button(
                        format!("rgb-default-{key}"),
                        t!("lights.outputs_default"),
                        !self.saving_output,
                        cx,
                        move |view, cx| view.set_output(key.clone(), None, cx),
                    ))
                })
                .child(self.order_picker(key, None, entry.part, cx));
            let mut group = panel_box()
                .child(
                    row()
                        .gap_3()
                        .flex_wrap()
                        .justify_between()
                        .child(card_title(title).min_w_0())
                        .child(actions),
                )
                .when(entry.map.fusion, |v| {
                    v.child(hint(if entry.map.logo.is_some() {
                        t!("lights.outputs_logo")
                    } else {
                        t!("lights.outputs_fusion")
                    }))
                })
                .children(self.rate_picker(key, &stats, cx))
                .children(data.lengths.get(key).and_then(LengthsEditor::budget_bar))
                .when(
                    data.external.contains(key)
                        && matches!(entry.part, Part::Motherboard | Part::Strip),
                    |v| v.child(hint(t!("device.argb.external"))),
                );
            if !ports.is_empty() {
                group = group.child(divider());
            }
            let pages = ports.len().div_ceil(PAGE).max(1);
            let current = data
                .pages
                .get(key)
                .copied()
                .unwrap_or_default()
                .min(pages - 1);
            if pages > 1 {
                let (prev, next) = (key.clone(), key.clone());
                group = group.child(
                    row()
                        .gap_2()
                        .child(button(
                            format!("channels-prev-{i}"),
                            "‹",
                            current > 0,
                            cx,
                            move |view, _| {
                                view.channels
                                    .pages
                                    .insert(prev.clone(), current.saturating_sub(1));
                            },
                        ))
                        .child(hint(format!("{} / {}", current + 1, pages)))
                        .child(button(
                            format!("channels-next-{i}"),
                            "›",
                            current + 1 < pages,
                            cx,
                            move |view, _| {
                                view.channels.pages.insert(next.clone(), current + 1);
                            },
                        )),
                );
            }
            for port in ports.iter().skip(current * PAGE).take(PAGE) {
                let name = if data
                    .lengths
                    .get(key)
                    .is_some_and(|e| matches!(e.target, Target::Razer(..)))
                    && let Some(n) = port.id.strip_prefix("output/Channel ")
                {
                    t!("razer.strip.channel", n)
                } else {
                    port.title(entry.map.logo == Some(port.start))
                };
                group = group
                    .child(
                        row()
                            .gap_3()
                            .flex_wrap()
                            .child(zones.control(port, name, cx))
                            .child(self.count_control(key, port, cx))
                            .child(self.port_options(key, port, entry.part, cx)),
                    )
                    .children(self.argb_controls(key, port, cx));
            }
            group = group.children(self.argb_save(key, cx));
            page = page.child(group);
        }
        if data.entries.is_empty() {
            page = page.child(hint(t!("lights.outputs_hint")));
        } else {
            page = page
                .child(hint(t!("lights.outputs_info")))
                .child(hint(t!("studio.order_hint")));
        }
        #[cfg(windows)]
        let page = page.children(outputs::virtual_outputs());
        page
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blocked_rate_write_never_holds_the_picker_and_keeps_order() {
        use std::fs::File;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rates.lock");
        let lock = File::create(&path).unwrap();
        lock.lock().unwrap();
        let (send, requests) = async_channel::bounded::<Option<RateWrite>>(32);
        let mut panel = RatePanel {
            send: Some(send),
            ..Default::default()
        };
        let (started, waiting) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let first = requests.recv_blocking().unwrap().unwrap();
            let handle = File::open(path).unwrap();
            started.send(()).unwrap();
            handle.lock().unwrap();
            let last = requests.recv_blocking().unwrap().unwrap();
            (first, last)
        });
        panel.request(Some(("strip".into(), Rate::Hz30)));
        waiting.recv_timeout(Duration::from_secs(3)).unwrap();
        panel.request(Some(("strip".into(), Rate::Hz60)));
        assert_eq!(panel.rate("strip"), Rate::Hz60);
        lock.unlock().unwrap();
        let (first, last) = worker.join().unwrap();
        assert_eq!((first.1, last.1), (Rate::Hz30, Rate::Hz60));
        panel.finish(Default::default(), Some((first.0, false)));
        assert!(panel.failed.contains("strip"));
        assert_eq!(panel.rate("strip"), Rate::Hz60);
        panel.finish(Default::default(), Some((last.0, true)));
        assert!(panel.pending.is_empty() && panel.failed.is_empty());
    }

    #[test]
    fn a_rate_is_offered_only_where_it_changes_something() {
        let device = |key: &str, shortest| pacing::Stats {
            device: key.into(),
            shortest,
            ..Default::default()
        };
        let stats = [
            device("strip/wled", pacing::FASTEST.as_micros() as u32),
            device("strip/e131", 25_000),
            device("motherboard/sdk", 60_000),
            // Otwarte, ale jeszcze bez pierwszej klatki.
            device("mouse/new", 0),
        ];
        assert_eq!(rate_choices(&stats, "strip/wled"), Rate::ALL);
        assert_eq!(rate_choices(&stats, "strip/e131"), [Rate::Auto, Rate::Hz30]);
        for key in ["motherboard/sdk", "mouse/new", "mouse/engine"] {
            assert!(rate_choices(&stats, key).is_empty(), "{key}");
        }
    }

    #[test]
    fn every_rate_has_its_own_label() {
        let labels: Vec<_> = Rate::ALL.map(rate_label).into();
        assert_eq!(labels[1..], ["30 Hz", "60 Hz", "120 Hz"]);
        assert_eq!(labels[0], t!("studio.rate_auto"));
    }

    #[test]
    fn razer_lengths_belong_to_identified_argb_controllers_only() {
        const RAZER: crate::Integration = crate::Integration {
            id: "razer",
            ..crate::devices::tests::FIXTURE
        };
        let report = |name: String, id: Option<&str>| crate::Report {
            entry: &RAZER,
            device: crate::DetectedDevice {
                name,
                kind: crate::DeviceKind::Strip,
                instance: id.map(String::from),
                shared_rgb: true,
            },
        };
        let mut inventory = crate::Inventory::default();
        let name = format!("Razer {}", razer_strip::NAME);
        inventory
            .reports
            .push(report("Razer fixed".into(), Some("fixed")));
        inventory.reports.push(report(name.clone(), None));
        assert!(razer(&inventory).is_empty());
        inventory
            .reports
            .push(report(format!("{name} #1"), Some("a")));
        assert!(matches!(razer(&inventory).as_slice(), [("a", _)]));
        inventory
            .reports
            .push(report(format!("{name} #2"), Some("b")));
        assert!(matches!(razer(&inventory).as_slice(), [("a", _), ("b", _)]));
    }

    #[test]
    fn invalid_numbers_never_jump_to_the_saved_count() {
        let mut f = Count::new("one", 60, 0, 80);
        for bad in ["81", "", " 2", "+2", "-2", "text", "999999999999999"] {
            f.draft = bad.into();
            assert_eq!(f.adjacent(true), None);
            assert_eq!(f.adjacent(false), None);
            assert_eq!(f.draft, bad);
        }
        f.draft = "79".into();
        assert_eq!(f.adjacent(true), Some(80));
        assert_eq!(f.adjacent(false), Some(78));
        f.step = 4;
        assert_eq!(f.value(), None);
        for n in 0..=f.intervals() {
            let next = f.at(n as f32 / f.intervals() as f32);
            assert_eq!(next, n * 4);
            f.draft = next.to_string();
            assert_eq!(f.adjacent(false), next.checked_sub(4));
            assert_eq!(f.adjacent(true), (next < 80).then_some(next + 4));
        }
    }

    #[test]
    fn the_same_limits_apply_to_equivalent_controllers() {
        let ports = razer_strip::CHANNELS
            .into_iter()
            .map(|name| argb::Port::new(format!("output/{name}"), name, 0, 0, 80).limits(64, 240))
            .collect::<Vec<_>>();
        for target in [
            Target::Razer("strip".into(), None),
            Target::Native("another".into(), ports.into(), vec![0; 6]),
        ] {
            let mut editor = LengthsEditor::new(target, None);
            for (last, total, valid) in [
                (0, 239, true),
                (1, 240, true),
                (2, 241, false),
                (6, 245, false),
            ] {
                for (field, n) in editor.fields.iter_mut().zip([80, 80, 79, last, 0, 0]) {
                    field.draft = n.to_string();
                }
                assert_eq!(editor.total(), Some(total));
                assert_eq!(editor.budget(), Some(240));
                assert_eq!(editor.values().is_some(), valid);
            }
            editor.fields[0].draft = "81".into();
            assert_eq!(editor.total(), None);
            assert_eq!(editor.values(), None);
            assert!(editor.changed());
        }
    }

    #[test]
    fn refresh_preserves_a_proposal_and_only_reconciles_the_same_controller() {
        let target = |id: &str, n| {
            Target::Razer(
                id.into(),
                Some(Lengths {
                    channels: [n, 0, 0, 0, 0, 0],
                }),
            )
        };
        let mut first = LengthsEditor::new(target("one", 60), None);
        first.fields[0].draft = "72".into();
        let same = LengthsEditor::new(target("one", 60), Some(first));
        assert_eq!(same.values().unwrap()[0], 72);
        let conflict = LengthsEditor::new(target("one", 66), Some(same));
        assert_eq!(conflict.conflict.as_ref().unwrap()[0], 66);
        assert_eq!(conflict.fields[0].saved, 60);
        assert_eq!(conflict.fields[0].draft, "72");
        assert!(conflict.values().is_none());
        let mut accepted = LengthsEditor::new(target("one", 72), Some(conflict));
        assert!(!accepted.changed());
        assert_eq!(accepted.values().unwrap()[0], 72);
        accepted.fields[0].draft = "31".into();
        let other = LengthsEditor::new(target("two", 10), Some(accepted));
        assert_eq!(other.values().unwrap()[0], 10);
        assert!(!other.changed());
    }

    #[test]
    fn zero_all_is_an_undoable_draft_and_never_resizes_fixed_ports() {
        let target = Target::Native(
            "controller".into(),
            vec![
                argb::Port::new("a", "LED", 30, 0, 80),
                argb::Port::new("b", "Gen2", 40, 40, 40),
            ]
            .into(),
            vec![60, 40],
        );
        let mut panel = Panel::default();
        panel.lengths.insert(
            "controller".into(),
            LengthsEditor::new(target.clone(), None),
        );
        panel.clear_lengths("controller");
        let edit = &panel.lengths["controller"];
        assert_eq!(edit.values().unwrap(), [0, 40]);
        assert_eq!(edit.fields[0].saved, 60);
        assert_eq!(edit.fields[0].initial, 30);
        let reverted = LengthsEditor::new(target, None);
        assert_eq!(reverted.values().unwrap(), [60, 40]);
    }

    #[test]
    fn empty_razer_connectors_have_distinct_ids_and_validate_both_limits() {
        let ports = razer_ports(Lengths {
            channels: [0, 12, 0, 0, 5, 32],
        });
        assert_eq!(ports.ports.len(), 6);
        assert_eq!(ports.ports[4].start, 12);
        assert_eq!(ports.ports[4].id, "output/Channel 5");
        let mut edit = LengthsEditor::new(Target::Razer("unit".into(), None), None);
        assert!(!edit.changed());
        for v in ["", "-2", "81", "abc"] {
            edit.fields[1].draft = v.into();
            assert!(edit.values().is_none());
        }
        for f in &mut edit.fields[..3] {
            f.draft = "80".into();
        }
        assert_eq!(edit.values().unwrap(), [80, 80, 80, 0, 0, 0]);
        edit.fields[4].draft = "1".into();
        assert!(edit.values().is_none());
    }
}
