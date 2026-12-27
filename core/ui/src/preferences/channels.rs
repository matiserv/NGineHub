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
        digital::Digital,
        razer_strip::{self, Lengths},
    },
    pacing,
};
use std::{collections::BTreeMap, time::Duration};

mod argb_panel;
const PAGE: usize = 12;

#[derive(Default)]
pub(super) struct Panel {
    rates: RatePanel,
    orders: Option<ChannelSettings>,
    entries: BTreeMap<String, Entry>,
    names: BTreeMap<String, aliases::Names>,
    lengths: BTreeMap<String, LengthsEditor>,
    pages: BTreeMap<String, usize>,
    duplicate: bool,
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

#[derive(Clone, PartialEq, Eq)]
enum Target {
    Digital(Family, u64, Digital),
    Razer(String, Option<Lengths>),
    Native(String, std::sync::Arc<[argb::Port]>, Vec<usize>),
}

struct Count {
    id: String,
    initial: u32,
    saved: u32,
    min: u32,
    max: u32,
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
            draft: saved.to_string(),
        }
    }

    fn value(&self) -> Option<u32> {
        self.draft
            .parse()
            .ok()
            .filter(|v| (self.min..=self.max).contains(v))
    }
}

struct LengthsEditor {
    target: Target,
    fields: Vec<Count>,
    pending: bool,
    failed: bool,
}

impl LengthsEditor {
    fn new(target: Target, previous: Option<Self>) -> Self {
        if let Some(editor) = previous
            && editor.target == target
        {
            return editor;
        }
        let fields = match &target {
            Target::Native(_, ports, counts) => ports
                .iter()
                .zip(counts)
                .map(|(p, n)| Count {
                    id: p.id.clone(),
                    initial: p.default_leds as u32,
                    saved: *n as u32,
                    min: p.min as u32,
                    max: p.max as u32,
                    draft: n.to_string(),
                })
                .collect(),
            Target::Digital(_, _, map) => map
                .ports()
                .iter()
                .zip(map.defaults())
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
        Self {
            target,
            fields,
            pending: false,
            failed: false,
        }
    }

    fn values(&self) -> Option<Vec<u32>> {
        let counts: Vec<u32> = self
            .fields
            .iter()
            .map(Count::value)
            .collect::<Option<_>>()?;
        if matches!(self.target, Target::Razer(..))
            && counts.iter().sum::<u32>() > razer_strip::MAX_TOTAL.into()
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

impl Settings {
    pub(super) fn refresh_outputs(&mut self, cx: &mut Context<Self>) {
        match self.tab {
            Tab::Channels => self.read_channels(cx),
            Tab::Outputs => self.read_outputs(cx),
            _ => {}
        }
    }

    pub(super) fn read_channels(&mut self, cx: &mut Context<Self>) {
        let mut next = Panel {
            rates: std::mem::take(&mut self.channels.rates),
            orders: ChannelSettings::load().ok(),
            entries: rgb_outputs::discovered(self.entries, cx),
            pages: std::mem::take(&mut self.channels.pages),
            ..Default::default()
        };
        self.notice = next.orders.is_none().then(|| t!("studio.channels_error"));
        if let Some(services) = cx.try_global::<Services>() {
            for integration in self.entries {
                let Some(RgbSupport::Controller(h)) = integration.rgb else {
                    continue;
                };
                let Some(roster) = services.sessions.roster(h.family) else {
                    continue;
                };
                if roster.session.attached() {
                    continue;
                }
                for device in roster.devices.iter() {
                    let Some(map) = device.digital.as_ref() else {
                        continue;
                    };
                    let key = device.key();
                    let target = Target::Digital(h.family, roster.revision, map.clone());
                    let editor = LengthsEditor::new(target, self.channels.lengths.remove(&key));
                    next.lengths.insert(key, editor);
                }
            }
        }
        if let Some(inventory) = cx.try_global::<crate::Inventory>() {
            let controllers = razer(inventory);
            next.duplicate = controllers.len() > 1;
            if let [(id, name)] = controllers.as_slice() {
                let key = lights::key(Part::Strip, id);
                match Lengths::load(id) {
                    Ok(saved) => {
                        let target = Target::Razer(id.to_string(), saved);
                        let editor = LengthsEditor::new(target, self.channels.lengths.remove(&key));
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
                    Err(_) => self.notice = Some(t!("razer.strip.read_failed")),
                }
            }
        }
        next.prepare_argb(&mut self.channels);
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

    fn save_counts(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.channels.valid_argb(key) {
            return;
        }
        let Some(editor) = self.channels.lengths.get_mut(key) else {
            self.save_argb(key, cx);
            return;
        };
        if editor.pending {
            return;
        }
        if !editor.changed() || matches!(editor.target, Target::Native(..)) {
            self.save_argb(key, cx);
            return;
        }
        let Some(counts) = editor.values() else {
            return;
        };
        let target = editor.target.clone();
        let Target::Digital(family, revision, ref map) = target else {
            if let Target::Razer(id, saved) = target {
                let inventory = cx.global::<crate::Inventory>();
                if inventory.scanning
                    || !matches!(razer(inventory).as_slice(),[(current,_)] if *current==id)
                    || Lengths::load(&id).ok() != Some(saved)
                {
                    editor.failed = true;
                    return;
                }
                let mut next = Lengths::default();
                for (n, count) in next.channels.iter_mut().zip(counts) {
                    *n = count as u8;
                }
                if !next.valid() || next.save(&id).is_err() {
                    editor.failed = true;
                    return;
                }
                self.save_argb(key, cx);
                crate::hardware::rescan(Family::Razer, cx);
                self.read_channels(cx);
            }
            return;
        };
        let Some(roster) = cx
            .try_global::<Services>()
            .and_then(|s| s.sessions.roster(family))
            .filter(|r| {
                !r.session.attached()
                    && r.revision == revision
                    && r.devices
                        .iter()
                        .any(|d| d.key() == key && d.digital.as_ref() == Some(map))
            })
        else {
            editor.failed = true;
            return;
        };
        editor.pending = true;
        let map = map.clone();
        let key = key.to_owned();
        self.field = None;
        cx.spawn(async move |this, cx| {
            let ok = cx
                .background_spawn(
                    async move { roster.session.resize_digital(&map, &counts).is_ok() },
                )
                .await;
            let _ = this.update(cx, |view, cx| {
                if ok {
                    view.save_argb(&key, cx);
                }
                if let Some(editor) = view.channels.lengths.get_mut(&key)
                    && editor.target == target
                {
                    editor.failed = !ok;
                    editor.pending = ok;
                    cx.notify();
                }
            });
            cx.update(|cx| crate::hardware::rescan(family, cx));
        })
        .detach();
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

    fn count_control(&self, key: &str, port: &Port, cx: &mut Context<Self>) -> gpui::Div {
        let field = self.channels.lengths.get(key).and_then(|editor| {
            editor
                .fields
                .iter()
                .find(|f| f.id == port.id)
                .map(|f| (editor, f))
        });
        let Some((editor, f)) = field else {
            return hint(format!("{} LED", port.count));
        };
        if f.min == f.max {
            return hint(t!("argb.size", f.saved)).text_color(rgb(GOOD));
        }
        if editor.pending {
            return hint(format!("{} LED", f.draft));
        }
        let base = format!("channel-count/{key}/{}", port.id);
        let (key, id) = (key.to_owned(), port.id.clone());
        let change = move |view: &mut Settings, value: String| {
            if let Some(editor) = view.channels.lengths.get_mut(&key)
                && !editor.pending
                && let Some(field) = editor.fields.iter_mut().find(|f| f.id == id)
            {
                field.draft = value;
                editor.failed = false;
            }
        };
        let input = change.clone();
        let value = text_field(
            base.clone(),
            &f.draft,
            "LED",
            self,
            cx,
            move |view, v, _| input(view, v),
        );
        let n = f.value().unwrap_or(f.saved);
        let step = match &editor.target {
            Target::Native(_, ports, _) => ports
                .iter()
                .find(|p| p.id == f.id)
                .map_or(1, |p| p.step as u32),
            _ => 1,
        };
        let down = change.clone();
        let less = icon_button(
            format!("{base}-minus"),
            Icon::Minus,
            t!("razer.strip.less"),
            n > f.min,
            cx,
            move |view, _| down(view, n.saturating_sub(step).to_string()),
        );
        let more = icon_button(
            format!("{base}-plus"),
            Icon::Plus,
            t!("razer.strip.more"),
            n < f.max,
            cx,
            move |view, _| change(view, (n + step).to_string()),
        );
        column()
            .gap_1()
            .child(
                row()
                    .gap_1()
                    .child(less)
                    .child(div().w(px(65.)).child(value))
                    .child(more)
                    .child(hint("LED")),
            )
            .child(hint(format!("{}–{} LED", f.min, f.max)).text_color(rgb(
                if f.value().is_some() {
                    TEXT_DIM
                } else {
                    WARNING
                },
            )))
    }

    pub(super) fn channel_panel(&self, cx: &mut Context<Self>) -> gpui::Div {
        let data = &self.channels;
        let mut page = panel_page()
            .child(heading(t!("studio.channels"), t!("studio.desc")))
            .when_some(self.notice, |page, msg| page.child(warning(msg)));
        if data.duplicate {
            page = page.child(warning(t!("razer.strip.duplicate")));
        }
        if data.entries.is_empty() {
            return page.child(hint(t!("lights.outputs_hint")));
        }
        let stats = pacing::stats();
        for (i, (key, entry)) in data.entries.iter().enumerate() {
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
            let mut group = card_with(title, self.order_picker(key, None, entry.part, cx))
                .children(self.rate_picker(key, &stats, cx));
            let ports = &entry.map.ports;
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
                let name = port.title(entry.map.logo == Some(port.start));
                let alias = data
                    .names
                    .get(key)
                    .and_then(|names| names.get(&port.alias_id()));
                let label = column()
                    .flex_1()
                    .min_w_0()
                    .child(alias.cloned().unwrap_or_else(|| name.clone()))
                    .children(alias.map(|_| hint(name)));
                group = group
                    .child(
                        row()
                            .gap_3()
                            .flex_wrap()
                            .child(label)
                            .child(self.count_control(key, port, cx))
                            .child(self.order_picker(key, Some(&port.id), entry.part, cx)),
                    )
                    .children(self.argb_controls(key, port, cx));
            }
            group = group.children(self.argb_save(i, key, cx));
            page = page.child(group);
        }
        page.child(hint(t!("studio.order_hint")))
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
