//! Mobile projections use the same validated draft, physical connector IDs,
//! LED budgets and compare-and-save path as the desktop RGB outputs page.
use super::*;
use ngine_core::{
    lights::channels::Mapping,
    mobile::{
        Access, Action,
        model::{Failure, Item, Result, token},
    },
};
use std::collections::BTreeSet;

const KINDS: [argb::Kind; 4] = [
    argb::Kind::Strip,
    argb::Kind::Fan,
    argb::Kind::Aio,
    argb::Kind::Custom,
];

pub(crate) struct Snapshot(Panel);
pub(crate) struct Transaction {
    key: String,
    part: Part,
    mapping: Mapping,
    orders: Vec<(Option<String>, Option<Order>)>,
    fields: Vec<String>,
    draft: Option<save::Save>,
    digital: bool,
    strip: bool,
}

pub(crate) struct Receipt {
    pub status: &'static str,
    pub message: &'static str,
    pub family: Option<Family>,
    pub reload: bool,
    pub fields: BTreeMap<String, &'static str>,
}

impl Snapshot {
    pub(crate) fn new(entries: &[Integration], cx: &App) -> Self {
        let mut panel = Panel {
            orders: Some(lights::channels::current()),
            entries: rgb_outputs::discovered(entries, cx),
            ..Default::default()
        };
        discover(&mut panel, &mut Panel::default(), entries, cx);
        Self(panel)
    }
    pub(crate) fn items(&self, allowed: &BTreeSet<String>, rights: &Access, out: &mut Vec<Item>) {
        for key in allowed {
            if let Some(item) = self.card(key, rights) {
                out.push(item)
            }
        }
    }

    fn card(&self, key: &str, rights: &Access) -> Option<Item> {
        let panel = &self.0;
        let entry = panel.entries.get(key)?;
        let map = &entry.map;
        let mapping = panel.orders.as_ref()?.mapping(entry.part, key);
        let mut item = Item::new(
            format!("rgb-channel-{}", token(key)),
            "rgb",
            format!("{} · {}", t!("studio.channels"), entry.name),
            entry.part.label(),
        );
        let order = |o: Order| (o.label(), o.label());
        item.select(
            "order",
            t!("mobile_devices.order"),
            mapping.base.label(),
            Order::ALL.map(order),
            true,
        );
        let len = panel.lengths.get(key);
        let hardware = len.is_some_and(|e| matches!(e.target, Target::Digital(..)));
        let tuning = panel.tuning.get(key);
        let mut unique = BTreeSet::new();
        for (i, p) in map.ports.iter().enumerate() {
            if !unique.insert(&p.id) {
                return None;
            }
            let name = p.title(map.logo == Some(p.start));
            let inherit = format!("{} · {}", t!("studio.inherit"), mapping.base.label());
            item.select(
                &format!("order-{i}"),
                &format!("{} · {}", name, t!("mobile_devices.order")),
                mapping.zone(&p.id).map_or("inherit", Order::label),
                std::iter::once(("inherit", inherit.as_str())).chain(Order::ALL.map(order)),
                true,
            );
            let Some(s) = tuning.and_then(|t| t.fields.get(&p.id)) else {
                continue;
            };
            let spec = panel.spec(key, &p.id);
            let step = spec.map_or(1, |p| p.step);
            let limit = spec.map_or(64, |p| p.max_devices);
            let field = len.and_then(|e| e.fields.iter().find(|f| f.id == p.id));
            let detected = len.is_some_and(|editor| match &editor.target {
                Target::Digital(_, _, digital, _) => digital
                    .ports()
                    .iter()
                    .any(|port| port.detected && format!("output/{}", port.name) == p.id),
                _ => false,
            });
            if let Some(f) = field.filter(|f| f.min < f.max && !detected) {
                item.range(
                    &format!("length-{i}"),
                    &format!("{name} · {}", t!("studio.unknown")),
                    f.saved,
                    [f.min, f.max, f.step],
                    "LED",
                    true,
                );
                if hardware && !rights.hardware {
                    item.fields.last_mut().unwrap()["writable"] = false.into();
                }
            } else {
                item.field(
                    &format!("fixed-{i}"),
                    &name,
                    "read",
                    t!("argb.size", p.count),
                    true,
                    false,
                );
            }
            item.field(
                &format!("active-{i}"),
                &format!("{} · {}", name, t!("mobile_devices.active")),
                "text",
                &s.active,
                true,
                true,
            );
            if step <= 1 && limit > 1 {
                item.range(
                    &format!("units-{i}"),
                    &format!("{} · {}", name, t!("argb.units", limit)),
                    s.devices.parse().ok()?,
                    [1, limit.try_into().ok()?, 1],
                    "",
                    true,
                );
            }
            let labels = [t!("argb.strip"), t!("argb.fan"), "AIO", t!("argb.custom")];
            item.select(
                &format!("kind-{i}"),
                &format!("{} · {}", name, t!("argb.options")),
                KINDS.iter().position(|k| *k == s.kind)?,
                labels.into_iter().enumerate(),
                true,
            );
            item.select(
                &format!("link-{i}"),
                &name,
                usize::from(s.parallel),
                [(0, t!("argb.chain")), (1, t!("argb.split"))],
                true,
            );
            item.select(
                &format!("direction-{i}"),
                &name,
                usize::from(s.reverse),
                [(0, t!("argb.forward")), (1, t!("argb.backward"))],
                true,
            );
        }
        if let Some(max) = len.and_then(LengthsEditor::budget) {
            item.field(
                "budget",
                t!("mobile_devices.budget"),
                "read",
                max,
                true,
                false,
            );
        }
        if panel.external.contains(key) {
            item.field(
                "external",
                "OpenRGB",
                "read",
                t!("device.argb.external"),
                true,
                false,
            );
        }
        // Include saved controller identity and port ordering. The opaque
        // hash is the only part of this document sent to the phone.
        let target = len.map(|e| &e.target);
        let base = tuning.map(|t| &t.base);
        item.version = token(&format!(
            "{key}|{map:?}|{target:?}|{base:?}|{:?}",
            item.fields
        ));
        item.action("apply", t!("mobile.apply"), true, true);
        if !rights.control {
            item.read_only()
        }
        Some(item)
    }

    pub(crate) fn prepare(
        mut self,
        cx: &App,
        allowed: &BTreeSet<String>,
        rights: &Access,
        a: &Action,
    ) -> Result<Transaction> {
        let key = allowed
            .iter()
            .find(|k| format!("rgb-channel-{}", token(k)) == a.target)
            .ok_or(Failure::Denied)?;
        self.card(key, rights)
            .ok_or(Failure::Unavailable)?
            .check(a)?;
        if a.changes.is_empty() {
            return Err(Failure::Invalid);
        }
        let panel = &mut self.0;
        let entry = panel.entries.get(key).ok_or(Failure::Unavailable)?;
        let part = entry.part;
        let mapping = panel
            .orders
            .as_ref()
            .ok_or(Failure::Unavailable)?
            .mapping(part, key);
        let mut orders = vec![];
        for (field, v) in &a.changes {
            let (kind, port) = match field.split_once('-') {
                None => (field.as_str(), None),
                Some((kind, i)) => {
                    let index = i.parse::<usize>().map_err(|_| Failure::Invalid)?;
                    let p = entry.map.ports.get(index).ok_or(Failure::Invalid)?;
                    (kind, Some(p.id.clone()))
                }
            };
            let value = v.as_str().unwrap_or_default();
            if kind == "order" {
                let chosen = if value == "inherit" && port.is_some() {
                    None
                } else {
                    Some(
                        Order::ALL
                            .into_iter()
                            .find(|o| o.label() == value)
                            .ok_or(Failure::Invalid)?,
                    )
                };
                orders.push((port, chosen));
                continue;
            }
            let id = port.ok_or(Failure::Invalid)?;
            if kind == "length" {
                let f = panel
                    .lengths
                    .get_mut(key)
                    .and_then(|e| e.fields.iter_mut().find(|f| f.id == id))
                    .ok_or(Failure::Invalid)?;
                f.draft = v.to_string();
                continue;
            }
            let adjustment = panel
                .tuning
                .get_mut(key)
                .and_then(|d| d.fields.get_mut(&id))
                .ok_or(Failure::Invalid)?;
            match kind {
                "active" => adjustment.active = value.trim().to_owned(),
                "units" => adjustment.devices = v.to_string(),
                "link" => adjustment.parallel = value == "1",
                "direction" => adjustment.reverse = value == "1",
                "kind" => {
                    adjustment.kind = value
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| KINDS.get(i))
                        .copied()
                        .ok_or(Failure::Invalid)?
                }
                _ => return Err(Failure::Invalid),
            }
        }
        let resize = panel.lengths.get(key).filter(|e| e.changed());
        let digital = resize.is_some_and(|e| matches!(e.target, Target::Digital(..)));
        let strip = resize.is_some_and(|e| matches!(e.target, Target::Razer(..)));
        if digital && !rights.hardware {
            return Err(Failure::Denied);
        }
        let draft = if panel.dirty(key) {
            if !panel.valid_argb(key) {
                return Err(Failure::Invalid);
            }
            Some(panel.prepare_save(key, cx).ok_or(Failure::Conflict)?)
        } else {
            None
        };
        if draft.is_none() && orders.is_empty() {
            return Err(Failure::Invalid);
        }
        Ok(Transaction {
            key: key.clone(),
            part,
            mapping,
            orders,
            fields: a.changes.keys().cloned().collect(),
            draft,
            digital,
            strip,
        })
    }
}

impl Transaction {
    /// Called off the event loop. No replay if a resize or persistence fails.
    pub(crate) fn commit(self, active: impl Fn() -> bool) -> Result<Receipt> {
        if !active() {
            return Err(Failure::Denied);
        }
        if !self.orders.is_empty()
            && ChannelSettings::load()
                .map_err(|_| Failure::Unavailable)?
                .mapping(self.part, &self.key)
                != self.mapping
        {
            return Err(Failure::Conflict);
        }
        let mut receipt = Receipt {
            status: "saved",
            message: t!("argb.saved"),
            family: None,
            reload: self.draft.is_some(),
            fields: self
                .fields
                .into_iter()
                .map(|k| (k, "unconfirmed"))
                .collect(),
        };
        if let Some(job) = self.draft {
            if !active() {
                return Err(Failure::Denied);
            }
            match job.commit() {
                Stage::Local => {}
                Stage::Strip => receipt.family = Some(Family::Razer),
                Stage::Refresh(check) => {
                    receipt.family = Some(check.family);
                    if !check.persisted {
                        if check.resized {
                            receipt.status = "partial";
                            for (field, result) in &mut receipt.fields {
                                if field.starts_with("length-") {
                                    *result = "verified";
                                }
                            }
                        } else {
                            receipt.status = "unconfirmed";
                        }
                        receipt.message = t!("argb.partial");
                        return Ok(receipt);
                    }
                    // resize_digital verifies the full returned geometry and
                    // identity after each resize before persisting.
                    receipt.status = "verified";
                    receipt.message = t!("argb.confirmed");
                }
                Stage::Conflict => return Err(Failure::Conflict),
                Stage::Partial => {
                    if self.strip {
                        receipt.family = Some(Family::Razer);
                        for (field, result) in &mut receipt.fields {
                            if field.starts_with("length-") {
                                *result = "saved";
                            }
                        }
                    }
                    receipt.status = "partial";
                    receipt.message = t!("argb.partial");
                    return Ok(receipt);
                }
                _ => return Err(Failure::Unavailable),
            }
        }
        for (field, result) in &mut receipt.fields {
            if field.starts_with("length-") && self.digital {
                *result = "verified";
            } else if !field.starts_with("order") {
                *result = "saved";
            }
        }
        if !self.orders.is_empty() {
            let result = if active() {
                ChannelSettings::update_if_current(
                    self.part,
                    &self.key,
                    &self.mapping,
                    &self.orders,
                )
            } else {
                Ok(false)
            };
            match result {
                Ok(true) => {
                    for (field, result) in &mut receipt.fields {
                        if field.starts_with("order") {
                            *result = "saved";
                        }
                    }
                }
                _ if receipt.reload => {
                    receipt.status = "partial";
                    receipt.message = if self.digital {
                        t!("argb.partial")
                    } else {
                        t!("mobile_devices.partial")
                    };
                }
                Ok(false) => return Err(Failure::Conflict),
                Err(_) => return Err(Failure::Unavailable),
            }
        }
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn razer_strip_has_the_same_limits_and_order_controls_as_the_desktop() {
        let key = "strip/usb-test";
        let map = razer_ports(Lengths::default());
        let target = Target::Razer("usb-test".into(), None);
        let mut panel = Panel {
            orders: Some(ChannelSettings::default()),
            ..Default::default()
        };
        panel.entries.insert(
            key.into(),
            Entry {
                name: "Razer".into(),
                part: Part::Strip,
                map,
            },
        );
        panel
            .lengths
            .insert(key.into(), LengthsEditor::new(target, None));
        panel.prepare_argb(&mut Panel::default());
        let snapshot = Snapshot(panel);
        let item = snapshot.card(key, &Access::full()).unwrap();
        let field = |id: &str| item.fields.iter().find(|f| f["key"] == id).unwrap();
        assert_eq!(field("length-0")["max"], razer_strip::MAX_CHANNEL);
        assert_eq!(field("budget")["value"], razer_strip::MAX_TOTAL);
        assert_eq!(field("order-0")["value"], "inherit");
        let read = snapshot.card(key, &Access::default()).unwrap();
        assert!(read.actions.is_empty());
        assert!(read.fields.iter().all(|f| f["writable"] == false));
    }
}
