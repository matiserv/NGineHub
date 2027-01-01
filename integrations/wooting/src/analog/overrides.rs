use super::*;

/// Keep the firmware's exact threshold values for untouched keys. Conversion
/// to hundredths of a millimetre is only for display and the changed field.
#[derive(Clone)]
pub(super) struct Actuations {
    scale: Scale,
    outer: Message,
    inner: Message,
    rows: Vec<Message>,
    thresholds: BTreeMap<u32, u32>,
}

impl Actuations {
    pub fn decode(mut outer: Message, scale: Scale) -> Result<Self, Error> {
        let mut found = None;
        for field in 1..=4 {
            if let Some(message) = outer.child(field)?
                && found.replace((field, message)).is_some()
            {
                return Err(BAD);
            }
        }
        if found.is_none() && outer != Message::default() {
            return Err(BAD);
        }
        let (field, mut inner) = found.unwrap_or_default();
        let mut rows = vec![];
        let mut thresholds = BTreeMap::new();
        let format = match field {
            1 | 2 => Scale::Byte,
            3 | 4 if scale == Scale::High => Scale::High,
            0 => scale,
            _ => return Err(BAD),
        };
        if matches!(field, 1 | 3) {
            rows = inner.children(1)?;
            if rows.len() != crate::models::ROWS {
                return Err(BAD);
            }
            for (row, entries) in rows.iter_mut().enumerate() {
                let values = match format {
                    Scale::Byte => entries.octets::<COLUMNS>(1)?.map(u32::from).to_vec(),
                    Scale::High => entries.numbers(1)?,
                };
                if values.len() != COLUMNS {
                    return Err(BAD);
                }
                for (column, n) in values.into_iter().enumerate() {
                    if n != 0 {
                        distance(n)?;
                        thresholds.insert(((row << 5) | column) as u32, n);
                    }
                }
                entries.remove(1);
            }
        } else {
            let shift = if format == Scale::High { 16 } else { 8 };
            for value in inner.numbers(1)? {
                let key = value & ((1 << shift) - 1);
                let limit = value >> shift;
                if key >= 255
                    || (format == Scale::Byte && limit > 255)
                    || distance(limit)? == 0
                    || thresholds.insert(key, limit).is_some()
                {
                    return Err(BAD);
                }
            }
        }
        inner.remove(1);
        outer.remove(field);
        Ok(Self {
            scale,
            outer,
            inner,
            rows,
            thresholds,
        })
    }

    pub fn value(&self, key: u32) -> Option<u32> {
        distance(*self.thresholds.get(&key)?)
            .ok()
            .filter(|&n| n != 0)
    }

    pub fn set(&mut self, key: u32, value: u32, default: u32) -> Result<(), Error> {
        if value == default {
            self.thresholds.remove(&key);
        } else {
            self.thresholds.insert(key, self.scale.raw(value)?);
        }
        Ok(())
    }

    pub fn encode(mut self) -> Result<Message, Error> {
        const FULL_AT: usize = 50;
        let high = self.scale == Scale::High;
        let field = if high { 3 } else { 1 };
        if self.rows.is_empty() && self.thresholds.len() >= FULL_AT {
            // Never drop opaque partial-profile extensions, or an unknown
            // address, by converting them to a dense matrix.
            if self.inner != Message::default()
                || self.thresholds.keys().any(|key| {
                    (key >> 5) as usize >= crate::models::ROWS || (key & 31) as usize >= COLUMNS
                })
            {
                return Err(Error::NoRoom);
            }
            self.rows = vec![Message::default(); crate::models::ROWS];
        }
        if self.rows.is_empty() {
            let shift = if high { 16 } else { 8 };
            for (key, value) in self.thresholds {
                self.inner.add(1, (value << shift) | key);
            }
            if self.inner != Message::default() {
                self.outer.append(field + 1, &self.inner.ordered());
            }
        } else {
            for (row, mut fields) in self.rows.into_iter().enumerate() {
                let values = (0..COLUMNS).map(|column| {
                    self.thresholds
                        .get(&(((row << 5) | column) as u32))
                        .copied()
                        .unwrap_or(0)
                });
                if high {
                    fields.set_packed(1, values);
                } else {
                    fields.set_octets(1, &values.map(|value| value as u8).collect::<Vec<_>>());
                }
                self.inner.append(1, &fields.ordered());
            }
            self.outer.append(field, &self.inner.ordered());
        }
        Ok(self.outer.ordered())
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
    scale: Scale,
    message: Message,
    entries: Vec<Group>,
    max: usize,
}

impl Groups {
    pub fn decode(
        mut message: Message,
        max: usize,
        base: Trigger,
        scale: Scale,
    ) -> Result<Self, Error> {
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
            scale,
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
            if config.number(1)?.map(distance).transpose()? != Some(state.press) {
                config.set(1, self.scale.raw(state.press)?);
            }
            if state.release == state.press {
                config.remove(2);
            } else if config.number(2)?.map(distance).transpose()? != Some(state.release) {
                config.set(2, self.scale.raw(state.release)?);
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
        let mut groups = Groups::decode(original, 10, BASE, Scale::High).unwrap();
        for key in 32..47 {
            groups.set(key, BASE).unwrap();
        }
        assert_eq!(groups.entries.len(), 2);
        let mut restored = Groups::decode(groups.encode().unwrap(), 10, BASE, Scale::High).unwrap();
        restored.set(34, Trigger { press: 105, ..BASE }).unwrap();
        let encoded = restored.encode().unwrap();
        assert_eq!(encoded.number(12).unwrap(), Some(759));
        let result = Groups::decode(encoded, 10, BASE, Scale::High).unwrap();
        assert_eq!(result.value(34).unwrap().press, 105);
        assert_eq!(result.value(35), Some(BASE));
    }

    #[test]
    fn old_group_capacity_is_enforced_before_output() {
        let mut groups = Groups::decode(Message::default(), 10, BASE, Scale::High).unwrap();
        for key in 1..=11 {
            groups.set(key, Trigger { press: key, ..BASE }).unwrap();
        }
        assert_eq!(groups.encode(), Err(Error::Unavailable));
    }

    #[test]
    fn returning_to_the_default_removes_only_that_override() {
        let mut original = Actuations::decode(Message::default(), Scale::High).unwrap();
        original.set(77, 114, 50).unwrap();
        original.set(83, 123, 50).unwrap();
        let mut decoded = Actuations::decode(original.encode().unwrap(), Scale::High).unwrap();
        assert_eq!(decoded.value(77), Some(114));
        decoded.set(77, 50, 50).unwrap();
        let decoded = Actuations::decode(decoded.encode().unwrap(), Scale::High).unwrap();
        assert_eq!(decoded.value(77), None);
        assert_eq!(decoded.value(83), Some(123));
    }

    #[test]
    fn both_matrix_formats_keep_exact_neighbour_values_and_extensions() {
        for scale in [Scale::Byte, Scale::High] {
            let mut profile = Actuations::decode(Message::default(), scale).unwrap();
            let raw = if scale == Scale::Byte { 79 } else { 20001 };
            profile.thresholds.insert(0, raw);
            for idx in 1..50 {
                let id = (idx / COLUMNS) * 32 + idx % COLUMNS;
                profile.set(id as u32, 120, 50).unwrap();
            }
            let encoded = profile.encode().unwrap();
            let full = if scale == Scale::Byte { 1 } else { 3 };
            assert!(encoded.child(full).unwrap().is_some());
            let mut fresh = Actuations::decode(encoded, scale).unwrap();
            fresh.outer.add(8, 551);
            fresh.inner.add(9, 552);
            fresh.rows[1].add(10, 553);
            fresh.set(32, 50, 50).unwrap();
            fresh.set(1, 240, 50).unwrap();
            let updated = Actuations::decode(fresh.encode().unwrap(), scale).unwrap();
            assert_eq!(updated.thresholds[&0], raw);
            assert_eq!(updated.value(1), Some(240));
            assert_eq!(updated.value(32), None);
            assert_eq!(updated.outer.number(8), Ok(Some(551)));
            assert_eq!(updated.inner.number(9), Ok(Some(552)));
            assert_eq!(updated.rows[1].number(10), Ok(Some(553)));
        }
    }

    #[test]
    fn legacy_partial_entries_and_unsupported_representations_are_never_mixed() {
        let mut partial = Message::default();
        partial.add(1, (79 << 8) | 0x61);
        partial.add(7, 447);
        let mut original = Message::default();
        original.append(2, &partial);
        let mut table = Actuations::decode(original.clone(), Scale::Byte).unwrap();
        table.set(0x63, 200, 100).unwrap();
        let result = table.encode().unwrap().child(2).unwrap().unwrap();
        assert_eq!(
            result.numbers(1).unwrap(),
            [(79 << 8) | 0x61, (128 << 8) | 0x63]
        );
        assert_eq!(result.number(7), Ok(Some(447)));
        original.append(4, &partial);
        assert!(Actuations::decode(original, Scale::High).is_err());
        for raw in [0x100, 0x3fff, 0x8000, u32::MAX] {
            assert!(distance(raw).is_err());
        }
        assert_eq!(Scale::High.raw(400), Ok(0x7fff));
        assert_eq!(Scale::Byte.raw(400), Ok(255));
    }
}
