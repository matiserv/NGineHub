//! Shared editor for fixed outputs and physical connectors. An empty active
//! field follows the length reported by the driver on each connection.
use super::*;
use argb::{Kind, Setup};

#[derive(Clone, PartialEq, Eq)]
struct Adjustment {
    active: String,
    devices: String,
    kind: Kind,
    reverse: bool,
    parallel: bool,
}
impl Adjustment {
    fn new(s: &Setup) -> Self {
        Self {
            active: s.active.map(|n| n.to_string()).unwrap_or_default(),
            devices: s.devices.to_string(),
            kind: s.kind,
            reverse: s.reverse,
            parallel: s.parallel,
        }
    }
    fn value(&self, n: usize, limit: usize) -> Option<Setup> {
        let active = if self.active.is_empty() {
            None
        } else {
            Some(self.active.parse().ok()?)
        };
        let devices = self.devices.parse().ok()?;
        if active.is_some_and(|a| a > n) || !(1..=limit).contains(&devices) {
            return None;
        }
        Some(Setup {
            length: None,
            active,
            devices,
            kind: self.kind,
            reverse: self.reverse,
            parallel: self.parallel,
        })
    }
}
type Fields = BTreeMap<String, Adjustment>;
pub(super) struct Draft {
    profile: String,
    original: Fields,
    fields: Fields,
    counts: Vec<(String, usize)>,
}

impl Panel {
    pub(super) fn prepare_argb(&mut self, old: &mut Panel) {
        for (key, entry) in &self.entries {
            let profile = entry.map.profile_key(key);
            if let Some(ports) = argb::ports(profile) {
                let target = Target::Native(
                    profile.to_owned(),
                    ports.clone(),
                    argb::lengths(profile, &ports),
                );
                self.lengths.insert(
                    key.clone(),
                    LengthsEditor::new(target, old.lengths.remove(key)),
                );
            }
            let counts = entry
                .map
                .ports
                .iter()
                .filter(|p| {
                    p.id.starts_with("output/")
                        && (p.count > 1
                            || entry.part == Part::Strip
                            || self
                                .lengths
                                .get(key)
                                .is_some_and(|e| e.fields.iter().any(|f| f.id == p.id)))
                })
                .map(|p| (p.id.clone(), p.count))
                .collect::<Vec<_>>();
            if counts.is_empty() {
                continue;
            }
            let saved = argb::current(profile);
            let original: Fields = counts
                .iter()
                .map(|(id, n)| {
                    let mut s = saved.get(id).cloned().unwrap_or_default();
                    if let Some(a) = s.active {
                        s.active = Some(a.min(*n));
                    }
                    if let Some(p) = argb::ports(profile)
                        .and_then(|ports| ports.iter().find(|p| p.id == *id).cloned())
                    {
                        if p.step > 1 {
                            s.devices = (*n / p.step).max(1);
                        }
                    }
                    (id.clone(), Adjustment::new(&s))
                })
                .collect();
            let draft = old
                .tuning
                .remove(key)
                .filter(|d| d.counts == counts && d.original == original && d.profile == profile)
                .unwrap_or_else(|| Draft {
                    profile: profile.to_owned(),
                    fields: original.clone(),
                    original,
                    counts,
                });
            self.tuning.insert(key.clone(), draft);
        }
    }

    fn count(&self, key: &str, id: &str) -> Option<usize> {
        if let Some(f) = self
            .lengths
            .get(key)
            .and_then(|e| e.fields.iter().find(|f| f.id == id))
        {
            return Some(f.value()? as usize);
        }
        Some(
            self.entries
                .get(key)?
                .map
                .ports
                .iter()
                .find(|p| p.id == id)?
                .count,
        )
    }
    fn spec(&self, key: &str, id: &str) -> Option<&argb::Port> {
        let Target::Native(_, ports, _) = &self.lengths.get(key)?.target else {
            return None;
        };
        ports.iter().find(|p| p.id == id)
    }
    fn config(&self, key: &str) -> Option<argb::Config> {
        let draft = self.tuning.get(key)?;
        let mut settings = (*argb::current(&draft.profile)).clone();
        for (id, adjustment) in &draft.fields {
            let n = self.count(key, id)?;
            let spec = self.spec(key, id);
            let mut s = adjustment.value(n, spec.map_or(64, |p| p.max_devices))?;
            if let Some(p) = spec {
                if p.step > 1 {
                    s.devices = (n / p.step).max(1);
                }
                if p.min != p.max && n != p.default_leds {
                    s.length = Some(n);
                }
            }
            settings.insert(id.clone(), s);
        }
        Some(settings)
    }
    pub(super) fn valid_argb(&self, key: &str) -> bool {
        self.config(key).is_some() && self.lengths.get(key).is_none_or(|e| e.values().is_some())
    }
    fn dirty(&self, key: &str) -> bool {
        self.tuning.get(key).is_some_and(|d| d.original != d.fields)
            || self.lengths.get(key).is_some_and(LengthsEditor::changed)
    }
}

impl Settings {
    pub(super) fn save_argb(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(config) = self.channels.config(key) else {
            return;
        };
        let draft = &self.channels.tuning[key];
        if argb::save(&draft.profile, config).is_err() {
            self.notice = Some(t!("hub.save_error"));
            return;
        }
        self.field = None;
        self.channels.tuning.remove(key);
        if self
            .channels
            .lengths
            .get(key)
            .is_some_and(|e| matches!(e.target, Target::Native(..)))
        {
            crate::device_panel::reload(cx);
        }
        self.read_channels(cx);
    }

    fn adjustment(&mut self, key: &str, id: &str) -> Option<&mut Adjustment> {
        self.channels.tuning.get_mut(key)?.fields.get_mut(id)
    }

    pub(super) fn argb_controls(
        &self,
        key: &str,
        port: &Port,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let data = &self.channels;
        let s = data.tuning.get(key)?.fields.get(&port.id)?;
        if data.lengths.get(key).is_some_and(|e| e.pending) {
            return None;
        }
        let spec = data.spec(key, &port.id);
        let limit = spec.map_or(64, |p| p.max_devices);
        let step = spec.map_or(1, |p| p.step);
        let n = data.count(key, &port.id).unwrap_or(port.count);
        let base = format!("argb/{key}/{}", port.id);
        let pair = || (key.to_owned(), port.id.clone());
        let (k, id) = pair();
        let active = text_field(
            format!("{base}/active"),
            &s.active,
            "Auto",
            self,
            cx,
            move |v, val, _| {
                if let Some(a) = v.adjustment(&k, &id) {
                    a.active = val;
                }
            },
        );
        let (k, id) = pair();
        let labels = [t!("argb.strip"), t!("argb.fan"), "AIO", t!("argb.custom")];
        let kinds = [Kind::Strip, Kind::Fan, Kind::Aio, Kind::Custom];
        let kind = select(
            format!("{base}/kind"),
            "",
            labels[kinds.iter().position(|v| *v == s.kind)?],
            labels.map(Into::into).into(),
            self,
            cx,
            move |v, i, _| {
                if let Some(a) = v.adjustment(&k, &id) {
                    a.kind = kinds[i];
                }
            },
        );
        let (k, id) = pair();
        let labels = [t!("argb.chain"), t!("argb.split")];
        let link = select(
            format!("{base}/link"),
            "",
            labels[usize::from(s.parallel)],
            labels.map(Into::into).into(),
            self,
            cx,
            move |v, i, _| {
                if let Some(a) = v.adjustment(&k, &id) {
                    a.parallel = i == 1;
                }
            },
        );
        let (k, id) = pair();
        let reverse = button(
            format!("{base}/reverse"),
            if s.reverse {
                t!("argb.backward")
            } else {
                t!("argb.forward")
            },
            true,
            cx,
            move |v, _| {
                if let Some(a) = v.adjustment(&k, &id) {
                    a.reverse = !a.reverse;
                }
            },
        );
        let (k, id) = pair();
        let test = button(
            format!("{base}/probe"),
            t!("argb.test"),
            !data.dirty(key)
                && n > 0
                && s.active != "0"
                && data
                    .entries
                    .get(key)?
                    .map
                    .enabled(&lights::outputs::current(), key, port),
            cx,
            move |_, _| argb::test_ends(k.clone(), id.clone()),
        );
        let (k, id) = pair();
        let reset = button(
            format!("{base}/reset"),
            t!("argb.reset"),
            true,
            cx,
            move |v, _| {
                if let Some(a) = v.adjustment(&k, &id) {
                    *a = Adjustment::new(&Setup::default());
                }
                if let Some(f) = v
                    .channels
                    .lengths
                    .get_mut(&k)
                    .and_then(|e| e.fields.iter_mut().find(|f| f.id == id))
                {
                    f.draft = f.initial.to_string();
                }
            },
        );
        let (k, id) = pair();
        let units = if step > 1 || limit == 1 {
            hint((n / step).max(1).min(limit).to_string())
        } else {
            div().w(px(52.)).child(text_field(
                format!("{base}/units"),
                &s.devices,
                "1",
                self,
                cx,
                move |v, val, _| {
                    if let Some(a) = v.adjustment(&k, &id) {
                        a.devices = val;
                    }
                },
            ))
        };
        let mut details = row()
            .flex_wrap()
            .gap_2()
            .child(hint(t!("argb.active")))
            .child(div().w(px(76.)).child(active))
            .child(div().w(px(146.)).child(kind))
            .child(hint(t!("argb.units", limit)))
            .child(units)
            .child(div().w(px(164.)).child(link));
        let devices = s.devices.parse::<usize>().unwrap_or(0);
        if step == 1 && devices > 0 && devices <= limit && n > 0 {
            let per = if s.parallel { n } else { n / devices };
            if s.parallel || n.is_multiple_of(devices) {
                details = details.child(hint(t!("argb.each", per)));
            }
        }
        Some(
            column()
                .gap_1()
                .child(details)
                .child(
                    row()
                        .flex_wrap()
                        .gap_2()
                        .child(reverse)
                        .child(test)
                        .child(reset),
                )
                .when(s.value(n, limit).is_none(), |v| {
                    v.child(warning(t!("argb.invalid")))
                }),
        )
    }

    pub(super) fn argb_save(
        &self,
        i: usize,
        key: &str,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let data = &self.channels;
        data.tuning.get(key)?;
        let editor = data.lengths.get(key);
        let valid = data.valid_argb(key);
        let pending = editor.is_some_and(|e| e.pending);
        let changed = data.dirty(key);
        let k = key.to_owned();
        let save = button_with(
            format!("channels-save-{i}"),
            Icon::Save,
            t!("device.argb.apply"),
            !pending && valid && changed,
            cx,
            move |v, cx| v.save_counts(&k, cx),
        );
        let mut info = column().gap_1().child(hint(t!("argb.help")));
        if let Some(e) = editor {
            let budget = match &e.target {
                Target::Razer(..) => razer_strip::MAX_TOTAL as usize,
                Target::Native(_, ports, _) => {
                    ports.iter().map(|p| p.budget).min().unwrap_or(usize::MAX)
                }
                Target::Digital(..) => usize::MAX,
            };
            if budget != usize::MAX {
                info = info.child(hint(t!("argb.total", budget)));
            }
            if e.failed {
                info = info.child(warning(t!("device.argb.failed")));
            }
        }
        if pending {
            info = info.child(hint(t!("device.busy")));
        } else if !valid {
            info = info.child(warning(t!("argb.invalid")));
        }
        Some(row().gap_3().child(info.min_w_0().flex_1()).child(save))
    }
}
