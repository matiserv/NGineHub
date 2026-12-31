//! Expose only typed values from already approved providers. Provider consent,
//! arbitrary buttons and unstructured provider output remain on the PC.
use super::*;
use ngine_core::extensions::{self, Device, Package, Widget as Control};

fn allowed(g: &Access) -> bool {
    manage(g) && g.control && g.hardware && login::allows(crate::extensions::ID)
}

fn id(package: &Package, device: &Device) -> String {
    format!("extension-{}", token(&package.instance(device)))
}

fn card(package: &Package, device: &Device) -> Option<Item> {
    if !package.enabled || package.failed || package.file_only {
        return None;
    }
    let mut item = Item::new(
        id(package, device),
        "hub",
        &device.name,
        &package.manifest.name,
    );
    for control in &device.controls {
        let key = token(&control.id);
        match &control.widget {
            Control::Toggle { value } => toggle(&mut item, &key, &control.label, *value, true),
            Control::Slider { min, max, value } => {
                let field = item.field(&key, &control.label, "slider", *value, true, true);
                field["min"] = (*min).into();
                field["max"] = (*max).into();
                field["step"] = 1.into();
            }
            Control::Button | Control::Text { .. } => (),
        }
    }
    if item.fields.is_empty() {
        return None;
    }
    item.version = version(&(&package.digest, &item.fields));
    item.action("apply", t!("mobile.apply"), true, true);
    Some(item)
}

pub(super) fn items(g: &Access, out: &mut Vec<Item>) {
    if !allowed(g) {
        return;
    }
    let catalog = extensions::catalog();
    for package in &catalog.packages {
        out.extend(package.devices.iter().filter_map(|d| card(package, d)));
    }
}

pub(super) fn act(req: &Request, a: &Action) -> Outcome {
    if !allowed(&req.access) {
        return Err(Failure::Denied);
    }
    let catalog = extensions::catalog();
    let (package, device) = catalog
        .packages
        .iter()
        .find_map(|p| {
            p.devices
                .iter()
                .find(|d| id(p, d) == a.target)
                .map(|d| (p, d))
        })
        .ok_or(Failure::Conflict)?;
    card(package, device).ok_or(Failure::Denied)?.check(a)?;
    if a.changes.is_empty() {
        return Err(Failure::Invalid);
    }
    // Validate the entire patch before making the first provider call.
    let commands = a
        .changes
        .iter()
        .map(|(key, value)| {
            let control = device
                .controls
                .iter()
                .find(|c| token(&c.id) == *key)
                .ok_or(Failure::Denied)?;
            Ok((&control.id, value))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut result = applied();
    for (control, value) in commands {
        access(req)?;
        if !allowed(&req.access) {
            return Err(Failure::Denied);
        }
        if extensions::set(package, &device.id, control, value.clone()).is_err() {
            result = Err(Failure::Unknown);
            break;
        }
    }
    // The provider responses carry no updated model. Refresh the authoritative
    // values, also after a partial failure, rather than pretending them saved.
    if req.active() && allowed(&req.access) {
        extensions::scan();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_approved_and_typed_extension_controls_can_be_submitted() {
        let device: Device = serde_json::from_value(json!({
            "id":"pad","name":"Pad","kind":"mouse","controls":[
                {"id":"volume","label":"Level","type":"slider","value":-4,"min":-10,"max":10},
                {"id":"launch","label":"Launch","type":"button"},
                {"id":"private","label":"Name","type":"text","value":"never-forward"},
            ]
        }))
        .unwrap();
        let mut package = Package {
            manifest: serde_json::from_value(
                json!({"api":1,"id":"pad","name":"Pad","vendor":"Test"}),
            )
            .unwrap(),
            digest: "internal".into(),
            enabled: false,
            failed: false,
            file_only: false,
            devices: vec![],
        };
        assert!(card(&package, &device).is_none());
        package.enabled = true;
        let item = card(&package, &device).unwrap();
        assert_eq!(item.fields.len(), 1);
        assert_eq!(item.fields[0]["min"], -10);
        let wire = serde_json::to_string(&item).unwrap();
        assert!(
            !wire.contains("Launch")
                && !wire.contains("never-forward")
                && !wire.contains("internal")
        );
    }
}
