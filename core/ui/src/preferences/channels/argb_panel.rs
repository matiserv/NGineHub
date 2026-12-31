//! Shared editor for fixed outputs and physical connectors. An empty active
//! field follows the length reported by the driver on each connection.
use super::*;
use argb::{Kind, Setup};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Adjustment {
    pub(super) active: String,
    pub(super) devices: String,
    pub(super) kind: Kind,
    pub(super) reverse: bool,
    pub(super) parallel: bool,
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
        if !self.active.bytes().all(|c| c.is_ascii_digit())
            || !self.devices.bytes().all(|c| c.is_ascii_digit())
        {
            return None;
        }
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
    pub(super) profile: String,
    pub(super) base: std::sync::Arc<argb::Config>,
    pub(super) conflict: bool,
    original: Fields,
    pub(super) fields: Fields,
}

impl Draft {
    pub(super) fn changed(&self) -> bool {
        self.fields != self.original
    }
}

impl Panel {
    pub(super) fn clear_lengths(&mut self, key: &str) {
        let Some(editor) = self.lengths.get_mut(key) else {
            return;
        };
        for f in &mut editor.fields {
            if f.min == 0 && f.max > 0 {
                f.draft = "0".into();
                if let Some(adjustment) = self
                    .tuning
                    .get_mut(key)
                    .and_then(|d| d.fields.get_mut(&f.id))
                {
                    adjustment.active.clear();
                }
            }
        }
        self.stage.remove(key);
    }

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
                    argb::is_port(&p.id)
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
                        && p.step > 1
                    {
                        s.devices = (*n / p.step).max(1);
                    }
                    (id.clone(), Adjustment::new(&s))
                })
                .collect();
            let draft = old
                .tuning
                .remove(key)
                .filter(|d| {
                    d.changed() && d.profile == profile && d.fields.keys().eq(original.keys())
                })
                .map(|mut draft| {
                    draft.conflict = saved != draft.base;
                    draft
                })
                .unwrap_or_else(|| Draft {
                    profile: profile.to_owned(),
                    base: saved,
                    conflict: false,
                    fields: original.clone(),
                    original,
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
    pub(super) fn spec(&self, key: &str, id: &str) -> Option<&argb::Port> {
        let Target::Native(_, ports, _) = &self.lengths.get(key)?.target else {
            return None;
        };
        ports.iter().find(|p| p.id == id)
    }
    pub(super) fn config(&self, key: &str) -> Option<argb::Config> {
        let draft = self.tuning.get(key)?;
        if draft.conflict {
            return None;
        }
        let mut settings = (*draft.base).clone();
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
    pub(super) fn dirty(&self, key: &str) -> bool {
        self.tuning.get(key).is_some_and(Draft::changed)
            || self.lengths.get(key).is_some_and(LengthsEditor::changed)
    }
}

impl Settings {
    pub(super) fn port_options(
        &self,
        key: &str,
        port: &Port,
        part: Part,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let data = &self.channels;
        let Some(adjustment) = data.tuning.get(key).and_then(|d| d.fields.get(&port.id)) else {
            return self.order_picker(key, Some(&port.id), part, cx);
        };
        let pair = (key.to_owned(), port.id.clone());
        let opened = data.expanded.contains(&pair);
        let invalid = data.count(key, &port.id).is_some_and(|n| {
            adjustment
                .value(n, data.spec(key, &port.id).map_or(64, |p| p.max_devices))
                .is_none()
        });
        column()
            .gap_1()
            .child(button_with(
                format!("argb/{key}/{}/details", port.id),
                if opened { Icon::Down } else { Icon::Right },
                t!("argb.options"),
                !data.stage(key).busy(),
                cx,
                move |v, _| {
                    v.field = None;
                    if !v.channels.expanded.remove(&pair) {
                        v.channels.expanded.insert(pair.clone());
                    }
                },
            ))
            .when(invalid && !opened, |v| v.child(warning(t!("argb.correct"))))
    }

    fn adjustment(&mut self, key: &str, id: &str) -> Option<&mut Adjustment> {
        if self.channels.stage(key).blocked() {
            return None;
        }
        self.channels.stage.remove(key);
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
        let locked = data.stage(key).blocked();
        if !data.expanded.contains(&(key.into(), port.id.clone())) {
            return None;
        }
        let spec = data.spec(key, &port.id);
        let limit = spec.map_or(64, |p| p.max_devices);
        let step = spec.map_or(1, |p| p.step);
        let n = data.count(key, &port.id)?;
        if locked {
            return Some(hint(t!("argb.size", n)));
        }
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
            move |_, _| argb::start_test(k.clone(), id.clone()),
        );
        let (k, id) = pair();
        let reset = button(
            format!("{base}/reset"),
            t!("argb.defaults"),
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
            .child(div().w(px(164.)).child(link))
            .child(self.order_picker(key, Some(&port.id), data.entries.get(key)?.part, cx));
        if step == 1
            && n > 0
            && let Some(setup) = s.value(n, limit)
        {
            let devices = setup.devices;
            let per = if s.parallel { n } else { n / devices };
            if s.parallel || n.is_multiple_of(devices) {
                details = details.child(hint(t!("argb.each", per)));
            }
        }
        Some(
            column()
                .gap_1()
                .child(hint(t!("argb.help")))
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_active_range_and_required_device_count_use_decimal_digits_only() {
        let mut adjustment = Adjustment::new(&Setup::default());
        assert_eq!(adjustment.value(24, 4).unwrap().active, None);
        for invalid in ["+1", "-1", " 1", "3.5", "25", "x"] {
            adjustment.active = invalid.into();
            assert!(adjustment.value(24, 4).is_none());
            adjustment.active = "24".into();
            adjustment.devices = invalid.into();
            assert!(adjustment.value(24, 4).is_none());
            adjustment.devices = "4".into();
        }
        assert_eq!(adjustment.value(24, 4).unwrap().active, Some(24));
        adjustment.devices.clear();
        assert!(adjustment.value(24, 4).is_none());
    }
}
