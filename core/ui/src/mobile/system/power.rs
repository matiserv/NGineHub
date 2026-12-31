//! Engine IO is restricted to the mobile worker thread.
use super::*;
use crate::integration_settings::{IdleProvider, idle_providers};
use ngine_core::{device::Error, lights::MAX_IDLE_MINUTES};
fn allowed(g: &Access) -> bool {
    manage(g) && g.control
}
fn id(p: &IdleProvider) -> String {
    format!("integration-power-{}", token(p.integration.id))
}
fn online(p: &IdleProvider) -> bool {
    login::allows(p.integration.id) && !(p.integration.isolated)()
}
fn card(key: String, name: &str, current: u16) -> Item {
    let mut i = Item::new(
        key,
        "hub",
        format!("{name} · {}", t!("steel.keyboard.power")),
        t!("steel.keyboard.applies_to"),
    );
    i.range(
        "idle",
        t!("steel.keyboard.idle"),
        current.into(),
        [0, MAX_IDLE_MINUTES.into(), 1],
        "min",
        true,
    );
    i.action("apply", t!("mobile.apply"), true, true);
    i.version = version(&current);
    i
}
fn load(p: &IdleProvider) -> Option<(Item, u16)> {
    if !online(p) {
        return None;
    }
    let current = (p.read)()?;
    Some((card(id(p), p.integration.name, current), current))
}
pub(super) fn items(g: &Access, out: &mut Vec<Item>) {
    if allowed(g) {
        out.extend(idle_providers().iter().filter_map(|p| load(p).map(|p| p.0)));
    }
}
pub(super) fn act(req: &Request, a: &Action) -> Outcome {
    if !allowed(&req.access) {
        return Err(Failure::Denied);
    }
    let provider = idle_providers()
        .iter()
        .find(|p| a.target == id(p))
        .ok_or(Failure::Denied)?;
    let (i, previous) = load(provider).ok_or(Failure::Unavailable)?;
    i.check(a)?;
    let minutes = integer(a.changes.get("idle").ok_or(Failure::Invalid)?)?;
    access(req)?;
    (provider.write)(previous, minutes, &|| req.active() && online(provider)).map_err(
        |e| match e {
            Error::ChangedMeanwhile => Failure::Conflict,
            Error::NotConfirmed => Failure::Unknown,
            _ => Failure::Unavailable,
        },
    )?;
    saved()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_control_uses_the_pc_range_and_requires_unrestricted_hub_control() {
        let mut grant = Access::full();
        assert!(allowed(&grant));
        grant.devices.push("one".into());
        assert!(!allowed(&grant));
        grant.devices.clear();
        grant.control = false;
        assert!(!allowed(&grant));
        grant.control = true;
        grant.hub = false;
        assert!(!allowed(&grant));
        let item = card("test".into(), "Example", 10);
        let mut a = Action {
            id: String::new(),
            target: item.id.clone(),
            version: item.version.clone(),
            action: "apply".into(),
            changes: Default::default(),
        };
        a.changes.insert("idle".into(), json!(MAX_IDLE_MINUTES));
        item.check(&a).unwrap();
        assert_eq!(
            card("test".into(), "Example", 12).check(&a),
            Err(Failure::Conflict)
        );
        a.changes.insert("idle".into(), json!(MAX_IDLE_MINUTES + 1));
        assert_eq!(item.check(&a), Err(Failure::Invalid));
        a.changes.insert("idle".into(), json!(0));
        a.changes.insert("trust_models".into(), json!(true));
        assert_eq!(item.check(&a), Err(Failure::Denied));
    }
}
