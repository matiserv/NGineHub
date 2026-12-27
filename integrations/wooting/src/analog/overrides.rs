use super::*;

/// Keep the firmware's exact threshold values for untouched keys. Conversion
/// to hundredths of a millimetre is only for display and the changed field.
#[derive(Clone)]
pub(super) struct Actuations {
    outer: Message,
    inner: Message,
    thresholds: BTreeMap<u32, u32>,
}

impl Actuations {
    pub fn decode(mut outer: Message) -> Result<Self, Error> {
        let mut inner = outer.child(4)?.unwrap_or_default();
        if outer.child(4)?.is_none() && !outer.bytes().is_empty() {
            return Err(BAD);
        }
        let mut thresholds = BTreeMap::new();
        for value in inner.numbers(1)? {
            let key = value & 0xffff;
            let limit = value >> 16;
            if key >= 255 || distance(limit)? == 0 || thresholds.insert(key, limit).is_some() {
                return Err(BAD);
            }
        }
        inner.remove(1);
        outer.remove(4);
        Ok(Self {
            outer,
            inner,
            thresholds,
        })
    }

    pub fn value(&self, key: u32) -> Option<u32> {
        distance(*self.thresholds.get(&key)?).ok()
    }

    pub fn set(&mut self, key: u32, value: u32, default: u32) -> Result<(), Error> {
        if value == default {
            self.thresholds.remove(&key);
        } else {
            self.thresholds.insert(key, raw(value)?);
        }
        Ok(())
    }

    pub fn encode(mut self) -> Message {
        for (key, value) in self.thresholds {
            self.inner.add(1, (value << 16) | key);
        }
        if !self.inner.bytes().is_empty() {
            self.outer.append(4, &self.inner);
        }
        self.outer
    }
}

#[derive(Clone)]
struct Group {
    /// Opaque fields, excluding the key array.
    message: Message,
    keys: Vec<u32>,
    state: Trigger,
}

#[derive(Clone)]
pub(super) struct Groups {
    message: Message,
    entries: Vec<Group>,
    max: usize,
}

impl Groups {
    pub fn decode(mut message: Message, max: usize, base: Trigger) -> Result<Self, Error> {
        let mut entries = vec![];
        let mut seen = BTreeSet::new();
        for mut group in message.children(1)? {
            let keys = group.numbers(1)?;
            if !(1..=10).contains(&keys.len())
                || entries.len() >= max
                || keys.iter().any(|key| *key >= 255 || !seen.insert(*key))
            {
                return Err(BAD);
            }
            group.remove(1);
            let state = match (group.child(2)?, group.number(3)?) {
                (Some(config), None) => Trigger::read(&config, false)?,
                (None, Some(on)) => Trigger {
                    enabled: flag(on)? && base.enabled,
                    ..base
                },
                _ => return Err(BAD),
            };
            entries.push(Group {
                message: group,
                keys,
                state,
            });
        }
        message.remove(1);
        Ok(Self {
            message,
            entries,
            max,
        })
    }

    pub fn value(&self, key: u32) -> Option<Trigger> {
        self.entries
            .iter()
            .find(|g| g.keys.contains(&key))
            .map(|g| g.state)
    }

    pub fn set(&mut self, key: u32, state: Trigger) -> Result<(), Error> {
        let mut message = Message::default();
        if let Some(old) = self.entries.iter_mut().find(|g| g.keys.contains(&key)) {
            message = old.message.clone();
            old.keys.retain(|&k| k != key);
        }
        let mut config = message.child(2)?.unwrap_or_default();
        message.remove(2);
        message.remove(3);
        if state.enabled {
            config.set(1, raw(state.press)?);
            if state.release == state.press {
                config.remove(2);
            } else {
                config.set(2, raw(state.release)?);
            }
            config.set(3, u32::from(state.continuous));
            message.append(2, &config);
        } else {
            message.add(3, 0);
        }
        self.entries.retain(|g| !g.keys.is_empty());
        if let Some(group) = self
            .entries
            .iter_mut()
            .find(|g| g.message == message && g.keys.len() < 10)
        {
            group.keys.push(key);
        } else {
            self.entries.push(Group {
                message,
                keys: vec![key],
                state,
            });
        }
        Ok(())
    }

    pub fn encode(mut self) -> Result<Message, Error> {
        if self.entries.len() > self.max {
            return Err(Error::Unavailable);
        }
        for mut group in self.entries {
            for key in group.keys {
                group.message.add(1, key);
            }
            self.message.append(1, &group.message);
        }
        Ok(self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: Trigger = Trigger {
        enabled: true,
        press: 42,
        release: 16,
        continuous: true,
    };

    #[test]
    fn one_key_never_overwrites_its_neighbours_or_unknown_extensions() {
        let mut original = Message::default();
        original.add(12, 759);
        let mut groups = Groups::decode(original, 10, BASE).unwrap();
        for key in 32..47 {
            groups.set(key, BASE).unwrap();
        }
        assert_eq!(groups.entries.len(), 2);
        let mut restored = Groups::decode(groups.encode().unwrap(), 10, BASE).unwrap();
        restored.set(34, Trigger { press: 105, ..BASE }).unwrap();
        let encoded = restored.encode().unwrap();
        assert_eq!(encoded.number(12).unwrap(), Some(759));
        let result = Groups::decode(encoded, 10, BASE).unwrap();
        assert_eq!(result.value(34).unwrap().press, 105);
        assert_eq!(result.value(35), Some(BASE));
    }

    #[test]
    fn old_group_capacity_is_enforced_before_output() {
        let mut groups = Groups::decode(Message::default(), 10, BASE).unwrap();
        for key in 1..=11 {
            groups.set(key, Trigger { press: key, ..BASE }).unwrap();
        }
        assert_eq!(groups.encode(), Err(Error::Unavailable));
    }

    #[test]
    fn returning_to_the_default_removes_only_that_override() {
        let mut original = Actuations::decode(Message::default()).unwrap();
        original.set(77, 114, 50).unwrap();
        original.set(83, 123, 50).unwrap();
        let mut decoded = Actuations::decode(original.encode()).unwrap();
        assert_eq!(decoded.value(77), Some(114));
        decoded.set(77, 50, 50).unwrap();
        let decoded = Actuations::decode(decoded.encode()).unwrap();
        assert_eq!(decoded.value(77), None);
        assert_eq!(decoded.value(83), Some(123));
    }
}
