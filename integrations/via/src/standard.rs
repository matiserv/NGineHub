//! Standard VIA does not export the matrix geometry. Use a matching user
//! definition or an independently identified matrix, never the USB name.
use crate::{actions::Codes, definition::Definition, names};
use ngine_core::{
    device::{Error, Input, Setting, Settings},
    protocols::qmk::{Port, keymap},
    t,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Model = (u16, u16);
type Matrix = (u8, u8);

#[derive(Debug, Clone, Copy)]
enum Address {
    Switch(u8, u8, u8),
    Wheel(u8, u8, bool),
}

#[derive(Debug)]
pub struct Via {
    matrix: Matrix,
    layers: u8,
    codes: Codes,
    controls: BTreeMap<Setting, Address>,
    macros: Option<(u8, u16)>,
    receiver: bool,
}

fn number(value: &Value) -> Option<u16> {
    if let Some(text) = value.as_str() {
        let hex = text
            .strip_prefix("0x")
            .or_else(|| text.strip_prefix("0X"))?;
        return u16::from_str_radix(hex, 16).ok();
    }
    value.as_u64()?.try_into().ok()
}

fn local(bytes: &[u8], model: Model, options: u32) -> Option<(Definition, BTreeSet<u8>)> {
    let json: Value = serde_json::from_slice(bytes).ok()?;
    if (number(&json["vendorId"])?, number(&json["productId"])?) != model {
        return None;
    }
    let mut encoders = BTreeSet::new();
    for row in json["layouts"]["keymap"].as_array()? {
        for item in row
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if item.split('\n').nth(9) == Some("e") {
                let (index, direction) = item.lines().next()?.split_once(',')?;
                let index = index.trim().parse::<u8>().ok()?;
                if index >= 8 || !matches!(direction.trim(), "0" | "1") {
                    return None;
                }
                encoders.insert(index);
            }
        }
    }
    Some((Definition::parse(bytes, options)?, encoders))
}

impl Via {
    pub fn probe(
        port: &mut dyn Port,
        model: Model,
        version: u16,
        file: Option<&[u8]>,
        options: u32,
    ) -> Result<Option<Self>, Error> {
        let receiver = model == (0x3434, 0xd030);
        let model = if receiver { (0x3434, 0x0a30) } else { model };
        let built_in = match (model, version) {
            ((0x7470, 0x0002), 11) => Some((12, 8)),
            ((0x3434, 0x0a30), 12) => Some((6, 16)),
            ((0x3434, pid), 9..=13) => crate::keychron::model(pid).map(|m| m.matrix),
            _ => None,
        };
        let (matrix, places, encoders) = match file {
            Some(bytes) => match local(bytes, model, options) {
                Some((def, encoders)) if built_in.is_none_or(|m| m == def.matrix) => {
                    (def.matrix, def.places, encoders)
                }
                _ => return Ok(None),
            },
            None => match built_in {
                Some(matrix) => (matrix, vec![], BTreeSet::new()),
                None => return Ok(None),
            },
        };
        let layers = keymap::layer_count(port)?;
        let (rows, cols) = matrix;
        if usize::from(rows) * usize::from(cols) * usize::from(layers) > 2048
            || (model == (0x3434, 0x0a30) && layers != 4)
        {
            return Ok(None);
        }
        let mut controls = BTreeMap::new();
        if places.is_empty() {
            // Keep stable names after a remap. A zero in every layer may be a hole.
            let mut used = BTreeSet::new();
            for layer in 0..layers {
                for (i, key) in keymap::read_layer(port, matrix, layer)?.iter().enumerate() {
                    if *key != 0 {
                        used.insert(((i / usize::from(cols)) as u8, (i % usize::from(cols)) as u8));
                    }
                }
            }
            for (row, col) in used {
                for layer in 0..layers {
                    controls.insert(
                        Setting::MatrixKey(layer, row, col),
                        Address::Switch(layer, row, col),
                    );
                }
            }
        } else {
            let base = keymap::read_layer(port, matrix, 0)?;
            let labels = places
                .iter()
                .map(|p| base[usize::from(p.row) * usize::from(cols) + usize::from(p.column)])
                .collect::<Vec<_>>();
            for (p, name) in places.iter().zip(names::assign(&places, &labels)) {
                let Some(key) = name else { continue };
                for layer in 0..layers {
                    controls.insert(
                        Setting::LayerKey(layer, key),
                        Address::Switch(layer, p.row, p.column),
                    );
                }
            }
            for index in encoders {
                for layer in 0..layers {
                    for direction in [false, true] {
                        controls.insert(
                            Setting::Encoder(layer, index, direction),
                            Address::Wheel(layer, index, direction),
                        );
                    }
                }
            }
        }
        if controls.is_empty() {
            return Ok(None);
        }
        let macros = keymap::macro_capacity(port).ok();
        Ok(Some(Self {
            matrix,
            layers,
            codes: Codes::new(if version >= 11 { 6 } else { 5 }),
            controls,
            macros,
            receiver,
        }))
    }

    pub fn read(&self, port: &mut dyn Port, mut settings: Settings) -> Result<Settings, Error> {
        if self.layers != keymap::layer_count(port)? {
            return Err(Error::ChangedMeanwhile);
        }
        let layers = (0..self.layers)
            .map(|id| keymap::read_layer(port, self.matrix, id))
            .collect::<Result<Vec<_>, _>>()?;
        let options = self.codes.choices(self.layers);
        for (&setting, &address) in &self.controls {
            let code = match address {
                Address::Switch(layer, row, col) => {
                    layers[usize::from(layer)]
                        [usize::from(row) * usize::from(self.matrix.1) + usize::from(col)]
                }
                Address::Wheel(layer, index, dir) => keymap::encoder(port, layer, index, dir)?,
            };
            settings = settings.with(setting, Input::choice(code.into(), &options));
        }
        if let Some((count, bytes)) = self.macros {
            settings.details.push((
                t!("device.layer.macros").into(),
                format!("{count} · {bytes} B"),
            ));
        }
        Ok(settings)
    }

    pub fn write(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<(), Error> {
        if self.layers != keymap::layer_count(port)? {
            return Err(Error::ChangedMeanwhile);
        }
        let options = self.codes.choices(self.layers);
        let mut plan = Vec::new();
        for setting in after.changed_from(before) {
            if !matches!(
                setting,
                Setting::LayerKey(..) | Setting::MatrixKey(..) | Setting::Encoder(..)
            ) {
                continue;
            }
            let address = *self.controls.get(&setting).ok_or(Error::ChangedMeanwhile)?;
            let code = after
                .number(setting)
                .filter(|n| options.iter().any(|o| o.value == *n))
                .ok_or(Error::Unavailable)?;
            let current = match address {
                Address::Switch(l, r, c) => keymap::read_key(port, l, r, c)?,
                Address::Wheel(l, i, d) => keymap::encoder(port, l, i, d)?,
            };
            if before.number(setting) != Some(current.into()) {
                return Err(Error::ChangedMeanwhile);
            }
            plan.push((address, code as u16));
        }
        for (address, code) in plan {
            if self.receiver {
                keymap::identify_k3(port, true)?;
            }
            match address {
                Address::Switch(l, r, c) => keymap::write_key(port, (l, r, c), code)?,
                Address::Wheel(l, i, d) => keymap::write_encoder(port, l, i, d, code)?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{
        device::{Origin, Storage, Value},
        protocols::qmk::Report,
    };

    struct Mock {
        model: u16,
        memory: [u16; 4],
        wheel: [u16; 4],
        writes: Vec<Report>,
    }

    impl Port for Mock {
        fn exchange(&mut self, mut req: Report) -> Result<Report, Error> {
            let a = usize::from(req[1]) * 2 + usize::from(req[3]);
            match req[0] {
                1 => {
                    req[2] = 12;
                    req[3..5].copy_from_slice(&0x3434_u16.to_be_bytes());
                    req[5..7].copy_from_slice(&self.model.to_be_bytes());
                }
                0x11 => req[1] = 2,
                0x12 => {
                    let start = usize::from(req[2]) / 2;
                    req[4..6].copy_from_slice(&self.memory[start].to_be_bytes());
                    req[6..8].copy_from_slice(&self.memory[start + 1].to_be_bytes());
                }
                4 => req[4..6].copy_from_slice(&self.memory[a].to_be_bytes()),
                5 => {
                    self.writes.push(req);
                    self.memory[a] = u16::from_be_bytes([req[4], req[5]]);
                }
                0x14 => req[4..6].copy_from_slice(&self.wheel[a].to_be_bytes()),
                0x15 => {
                    self.writes.push(req);
                    self.wheel[a] = u16::from_be_bytes([req[4], req[5]]);
                }
                0x0c => req[1] = 3,
                0x0d => req[2] = 64,
                _ => panic!("unsupported {req:?}"),
            }
            Ok(req)
        }
    }
    const FILE:&[u8]=br#"{"vendorId":"0x1234","productId":5,"matrix":{"rows":1,"cols":2},"layouts":{"keymap":[["0,0","0,1","0,0\n\n\n\n\n\n\n\n\ne"]]}}"#;
    fn mock() -> Mock {
        Mock {
            model: 0x0a30,
            memory: [4, 5, 6, 7],
            wheel: [8, 9, 10, 11],
            writes: vec![],
        }
    }
    fn empty() -> Settings {
        Settings::new(Storage::Device, Origin::Device)
    }

    #[test]
    fn layout_is_bound_to_physical_board_and_layer() {
        let mut bus = mock();
        assert!(
            Via::probe(&mut bus, (0x1234, 6), 11, Some(FILE), 0)
                .unwrap()
                .is_none()
        );
        assert!(
            Via::probe(&mut bus, (0x1234, 5), 11, None, 0)
                .unwrap()
                .is_none()
        );
        let via = Via::probe(&mut bus, (0x1234, 5), 11, Some(FILE), 0)
            .unwrap()
            .unwrap();
        let before = via.read(&mut bus, empty()).unwrap();
        assert_eq!(before.details[0].1, "3 · 64 B");
        let mut after = before.clone();
        assert!(after.set(Setting::LayerKey(1, 4), Value::Number(12)));
        assert!(after.set(Setting::Encoder(0, 0, true), Value::Number(13)));
        bus.wheel[1] = 44;
        assert_eq!(
            via.write(&mut bus, &before, &after),
            Err(Error::ChangedMeanwhile)
        );
        assert!(bus.writes.is_empty());
        bus.wheel[1] = 9;
        via.write(&mut bus, &before, &after).unwrap();
        assert_eq!(bus.memory, [4, 5, 12, 7]);
        assert_eq!(bus.wheel, [8, 13, 10, 11]);
        via.read(&mut bus, empty())
            .unwrap()
            .confirm(&before, &after)
            .unwrap();
    }

    #[test]
    fn receiver_requires_paired_keyboard_and_correct_layer_count() {
        let mut bus = mock();
        assert_eq!(keymap::identify_k3(&mut bus, true).unwrap().via, 12);
        assert!(
            Via::probe(&mut bus, (0x3434, 0xd030), 12, None, 0)
                .unwrap()
                .is_none()
        );
        bus.model = 0x0a31;
        assert_eq!(keymap::identify_k3(&mut bus, true), Err(Error::OtherModel));
        assert!(bus.writes.is_empty());
    }
}
