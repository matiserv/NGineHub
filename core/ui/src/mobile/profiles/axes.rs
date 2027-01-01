//! Profile edits only. Listing keys must not open the keyboard or create a pad.
use super::*;
use ngine_core::analog::{self, Mapping};

pub(super) fn cards(base: &str, name: &str, device: &Device, d: &Deck, items: &mut Vec<Item>) {
    if device.mouse {
        return;
    }
    let source = analog::source(device);
    let keys = source.as_ref().map_or(&[][..], |s| s.keys());
    for (index, p) in d.profiles.iter().enumerate() {
        if p.axes.is_some() || !keys.is_empty() {
            let mut item = card(base, name, d, index, keys);
            if let Some(note) = source.as_ref().and_then(|board| board.note()) {
                item.read("device-guide", t!("analog.title"), note);
            }
            items.push(item);
        }
    }
}

fn initial(p: &Profile, keys: &[u8]) -> Mapping {
    p.axes.unwrap_or_else(|| {
        let mut map = Mapping::default();
        for key in &mut map.keys {
            if !keys.contains(key) {
                *key = 0;
            }
        }
        map
    })
}

fn card(base: &str, name: &str, d: &Deck, index: usize, keys: &[u8]) -> Item {
    let p = &d.profiles[index];
    let mut item = Item::new(
        format!("profile-{base}-axes-{index}"),
        "profile",
        t!("analog.title"),
        format!("{name} · {}", p.name),
    );
    item.version = version(&(base, index, keys, d));
    let map = initial(p, keys);
    item.field(
        "axes",
        t!("analog.title"),
        "toggle",
        p.axes.is_some(),
        false,
        true,
    );
    item.read(
        "guide",
        t!("binding_editor.assignments"),
        t!("analog.guide"),
    );
    if keys.is_empty() || p.axes.is_some_and(|m| !m.supported(keys)) {
        item.read("missing", t!("analog.title"), t!("analog.missing"));
    }
    if !keys.is_empty() {
        let start = item.fields.len();
        let labels = [
            "← LX", "→ LX", "↓ LY", "↑ LY", "← RX", "→ RX", "↓ RY", "↑ RY", "LT", "RT",
        ];
        for (i, label) in labels.into_iter().enumerate() {
            let choices = std::iter::once((0, t!("analog.none").to_string())).chain(
                keys.iter()
                    .copied()
                    .filter(|k| (4..=0xe7).contains(k))
                    .map(|k| (k, ngine_core::keys::hid_name(k))),
            );
            item.select(&format!("axis-{i}"), label, map.keys[i], choices, true);
        }
        item.range(
            "dead",
            t!("analog.dead"),
            map.dead.into(),
            [0, 99, 1],
            "%",
            true,
        );
        item.range(
            "full",
            t!("analog.full"),
            map.full.into(),
            [1, 100, 1],
            "%",
            true,
        );
        for f in &mut item.fields[start..] {
            f["showIf"] = json!({"key":"axes","values":[true]});
        }
    }
    item.action("apply", t!("mobile.apply"), true, true);
    item
}

pub(super) fn apply(base: &str, name: &str, dev: &Device, d: &mut Deck, a: &Action) -> Result {
    if dev.mouse {
        return Err(Failure::Denied);
    }
    let index = a
        .target
        .strip_prefix(&format!("profile-{base}-axes-"))
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|&n| n < d.profiles.len())
        .ok_or(Failure::Invalid)?;
    let source = analog::source(dev);
    let keys = source.as_ref().map_or(&[][..], |s| s.keys());
    if keys.is_empty() && d.profiles[index].axes.is_none() {
        return Err(Failure::Unavailable);
    }
    card(base, name, d, index, keys).check(a)?;
    let p = &mut d.profiles[index];
    let enabled = a
        .changes
        .get("axes")
        .and_then(Value::as_bool)
        .unwrap_or(p.axes.is_some());
    if !enabled {
        if a.changes.len() != 1 || !a.changes.contains_key("axes") {
            return Err(Failure::Invalid);
        }
        p.axes = None;
        return Ok(());
    }
    let mut map = initial(p, keys);
    for (i, key) in map.keys.iter_mut().enumerate() {
        if let Some(value) = a.changes.get(&format!("axis-{i}")) {
            *key = value
                .as_str()
                .and_then(|s| s.parse().ok())
                .ok_or(Failure::Invalid)?;
        }
    }
    if let Some(dead) = a.changes.get("dead").and_then(Value::as_u64) {
        map.dead = dead as u8;
    }
    if let Some(full) = a.changes.get("full").and_then(Value::as_u64) {
        map.full = full as u8;
    }
    if !map.supported(keys) {
        return Err(Failure::Invalid);
    }
    p.axes = Some(map);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Error;

    struct TestSource(&'static [u8]);
    impl analog::Source for TestSource {
        fn keys(&self) -> &[u8] {
            self.0
        }
        fn open(&self, _: analog::Keys) -> std::result::Result<Box<dyn analog::Reader>, Error> {
            panic!("An editable catalogue must not start a reader")
        }
    }

    fn source(keys: &'static [u8]) -> Arc<dyn analog::Source> {
        Arc::new(TestSource(keys))
    }

    #[test]
    fn phone_maps_only_the_requested_profile_and_unit_without_enabling_the_deck() {
        let dev = Device {
            provider: "mobile-test-axes".into(),
            instance: "one".into(),
            mouse: false,
        };
        let twin = Device {
            instance: "two".into(),
            ..dev.clone()
        };
        analog::register(
            &dev.provider,
            [
                (dev.instance.clone(), source(&[4, 7, 22, 26, 44])),
                (twin.instance.clone(), source(&[4, 7, 22, 26])),
            ],
        );
        let mut deck = Deck::default();
        deck.profiles.push(Profile {
            name: "Target".into(),
            ..Default::default()
        });
        let mut items = vec![];
        cards("id", "Board", &dev, &deck, &mut items);
        assert_eq!(items.len(), 2);
        let mut a = Action {
            id: String::new(),
            target: items[1].id.clone(),
            action: "apply".into(),
            version: items[1].version.clone(),
            changes: json!({"axes":true, "axis-9":"44", "dead":8, "full":88})
                .as_object()
                .unwrap()
                .clone(),
        };
        assert_eq!(
            apply("id", "Board", &twin, &mut deck, &a),
            Err(Failure::Conflict)
        );
        let limited = Access {
            profiles: true,
            ..Default::default()
        };
        assert_eq!(authorize(&limited, "id", &deck, &a), Err(Failure::Denied));
        assert!(authorize(&Access::full(), "id", &deck, &a).is_ok());
        let stale = a.clone();
        let old = deck.clone();
        a.changes.insert("axis-9".into(), "4".into());
        assert_eq!(
            apply("id", "Board", &dev, &mut deck, &a),
            Err(Failure::Invalid)
        );
        assert_eq!(old, deck);
        a.changes.insert("axis-9".into(), "44".into());
        apply("id", "Board", &dev, &mut deck, &a).unwrap();
        assert_eq!(deck.profiles[0].axes, None);
        let map = deck.profiles[1].axes.unwrap();
        assert_eq!((map.dead, map.full, map.keys[9]), (8, 88, 44));
        assert!(!deck.enabled && !deck.replace && deck.selected == 0);
        assert_eq!(
            apply("id", "Board", &dev, &mut deck, &stale),
            Err(Failure::Conflict)
        );
        analog::register(&dev.provider, []);
        assert_eq!(
            apply("id", "Board", &dev, &mut deck, &stale),
            Err(Failure::Conflict)
        );
        a.version = card("id", "Board", &deck, 1, &[]).version;
        a.changes = json!({"axes":false}).as_object().unwrap().clone();
        apply("id", "Board", &dev, &mut deck, &a).unwrap();
        assert_eq!(deck, old);
    }
}
