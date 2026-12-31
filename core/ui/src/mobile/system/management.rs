//! Hub session changes and scoped local backups. None of these commands
//! accepts a program, a file name, raw settings, or a new PC permission.
use super::*;
use crate::Integration;
use ngine_core::openrgb::usb;

fn module(cx: &App, entry: &'static Integration, grant: &Access) -> Item {
    let optional = entry.id == usb::ID;
    let active = login::allows(entry.id);
    let usb_enabled = optional && usb::enabled();
    let mut item = Item::new(
        format!("hub-module-{}", token(entry.id)),
        "hub",
        crate::host::title(entry),
        (entry.description)(),
    );
    item.version = version(&(entry.id, active, usb_enabled));
    if (entry.isolated)() {
        return item;
    }
    toggle(
        &mut item,
        "session",
        t!("mobile_system.session"),
        active,
        false,
    );
    if let Some(state) = cx.try_global::<status::Status>() {
        let writable = state.outside && !state.broken && status::STARTUP.available();
        let startup = startup(cx, Some(entry), writable);
        item.fields.extend(startup.fields);
    }
    if optional {
        item.field(
            "usb",
            t!("rgbngine.enable"),
            "toggle",
            usb_enabled,
            true,
            grant.hardware,
        );
    }
    item.action("apply", t!("mobile.apply"), false, true);
    if active && (!optional || usb_enabled) {
        if entry.sound.is_none() && crate::sync::can_restart(entry, cx) {
            item.action("restart", t!("mobile.rescan"), true, true);
        }
        let label = if entry.id == crate::extensions::ID {
            t!("mobile_system.external")
        } else {
            t!("mobile_system.settings")
        };
        item.action("configure", label, true, true);
    }
    item.version = version(&(entry.id, &item.fields, &item.actions));
    item
}

fn apply_module(cx: &mut App, req: &Request, a: &Action) -> Outcome {
    let entry = entries(cx)
        .iter()
        .find(|e| format!("hub-module-{}", token(e.id)) == a.target)
        .ok_or(Failure::Conflict)?;
    module(cx, entry, &req.access).check(a)?;
    access(req)?;
    if a.action != "apply" && !a.changes.is_empty() {
        return Err(Failure::Invalid);
    }
    match a.action.as_str() {
        "restart" => {
            crate::sync::restart(entry, cx);
            requested()
        }
        "configure" => {
            let page = if entry.sound.is_some() {
                crate::sound::PAGE
            } else {
                entry.id
            };
            cx.global::<crate::Navigation>().show(page);
            requested()
        }
        "apply" => {
            let usb = a.changes.get("usb").map(boolean).transpose()?;
            if usb.is_some() && (entry.id != usb::ID || !req.access.hardware) {
                return Err(Failure::Denied);
            }
            let login = a.changes.get("login").map(boolean).transpose()?;
            let old = login::enabled(entry, cx);
            if let Some(on) = login
                && !login::set(entry, entries(cx), on, cx)
            {
                return Err(Failure::Unavailable);
            }
            if let Some(on) = usb {
                if !status::edit(cx, |p| p.rgbngine = on) {
                    if login.is_some() && !login::set(entry, entries(cx), old, cx) {
                        return Err(Failure::Unknown);
                    }
                    return Err(Failure::Unavailable);
                }
                usb::set_enabled(on);
                if !on {
                    crate::sync::suspend(entry, cx);
                }
            }
            if let Some(enabled) = a
                .changes
                .get("session")
                .map(boolean)
                .transpose()?
                .or(usb.filter(|x| *x))
            {
                if enabled {
                    login::wake(entry.id, cx);
                } else {
                    login::suspend(entry, cx);
                }
            }
            Inventory::refresh(cx);
            crate::device_panel::reload(cx);
            cx.refresh_windows();
            if usb.is_some() || login.is_some() {
                saved()
            } else {
                applied()
            }
        }
        _ => Err(Failure::Denied),
    }
}

pub(super) fn items(cx: &App, g: &Access, out: &mut Vec<Item>) {
    let mut permissions = Item::new(
        "hub-grants",
        "hub",
        t!("mobile.permissions"),
        t!("mobile_system.grants"),
    );
    for (key, label, on) in [
        ("control", t!("mobile.control"), g.control),
        ("profiles", t!("mobile.profiles"), g.profiles),
        ("hardware", t!("mobile.hardware"), g.hardware),
        ("reports", t!("mobile.reports"), g.reports),
        ("clips", t!("mobile.clips"), g.clips),
        ("hub", t!("mobile.hub"), g.hub),
    ] {
        permissions.read(key, label, on);
    }
    permissions.version = version(&permissions.fields);
    out.push(permissions);
    out.extend(entries(cx).iter().map(|e| module(cx, e, g)));
    backups::ui_items(cx, g, out);
}

pub(super) fn act(cx: &mut App, req: &Request, a: &Action) -> Outcome {
    if !manage(&req.access) {
        return Err(Failure::Denied);
    }
    if a.target.starts_with("hub-module-") {
        return apply_module(cx, req, a);
    }
    backups::ui_act(cx, req, a)
}
