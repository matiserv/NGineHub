//! Intersect the actual lighting routes with the owner phone's selected units.
//! A companion RGB integration inherits the grant of its physical device.
use super::*;
use crate::preferences::mobile_ports::{Snapshot, Transaction};
use ngine_core::lights;
use std::collections::BTreeSet;

pub(super) type Report = crate::preferences::mobile_ports::Receipt;
pub(super) struct Job(Transaction);

fn snapshot(cx: &App, rights: &Access) -> (Snapshot, BTreeSet<String>) {
    let inventory = cx.global::<Inventory>();
    let mut entries = vec![];
    let mut allowed = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let connected = devices(cx);
    for report in inventory.lighting() {
        if !entries
            .iter()
            .any(|e: &crate::Integration| e.id == report.entry.id)
        {
            entries.push(*report.entry);
        }
        let Some(instance) = report
            .device
            .instance
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        else {
            continue;
        };
        let key = lights::key(report.device.kind.art(), instance);
        if !seen.insert(key.clone()) {
            allowed.remove(&key);
            continue;
        }
        let mut owners = connected.iter().filter(|(_, device)| {
            device.functions.iter().any(|f| {
                f.device.kind == report.device.kind
                    && f.device.instance.as_deref() == Some(instance)
            })
        });
        if let Some((id, _)) = owners.next() {
            if owners.next().is_none() && rights.permits(id) {
                allowed.insert(key);
            }
        } else if rights.devices.is_empty() {
            allowed.insert(key);
        }
    }
    (Snapshot::new(&entries, cx), allowed)
}

pub(super) fn items(cx: &App, access: &Access, out: &mut Vec<Item>) {
    let (ports, allowed) = snapshot(cx, access);
    ports.items(&allowed, access, out);
}

pub(super) fn prepare(cx: &App, req: &Request, a: &Action) -> Result<Job> {
    access(req)?;
    if cx.global::<Inventory>().scanning {
        return Err(Failure::Unavailable);
    }
    let (ports, allowed) = snapshot(cx, &req.access);
    ports.prepare(cx, &allowed, &req.access, a).map(Job)
}

impl Job {
    pub(super) fn execute(self, req: &Request) -> Outcome {
        self.0.commit(|| req.active()).map(Response::Channels)
    }
}

pub(super) fn finish(report: Report, req: Request, cx: &mut App) {
    if report.reload {
        crate::device_panel::reload(cx);
    }
    if let Some(family) = report.family {
        crate::hardware::rescan(family, cx);
    }
    req.respond(
        200,
        json!({"status":report.status,"message":report.message,"fields":report.fields}),
    );
}
