//! Własność wynika z możliwości sterowania daną sztuką. Samo rozpoznanie
//! modelu, poziom baterii i ustawienia myszy nie rezerwują oświetlenia.
use crate::{Integration, OpenLights, Report, RgbSupport};
use ngine_core::{adapters::HardwareSnapshot, openrgb::Family};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    sync::{LazyLock, RwLock},
};

#[derive(Clone, Copy)]
enum Route {
    Direct(&'static str, OpenLights),
    Managed(Family),
    Independent,
}

impl Route {
    fn accepts_sdk(self, family: Family) -> bool {
        matches!(self,Self::Managed(f) if f==family)
    }
}

type Routes = BTreeMap<String, Route>;
static CURRENT: LazyLock<RwLock<Routes>> = LazyLock::new(Default::default);

thread_local! {
    // Detektory mogą równolegle działać w skanie diagnostycznym. Pojedyncze
    // odczyty panelu poza skanem nie zmieniają przypisania kontrolerów.
    static DETECTED:RefCell<Option<BTreeMap<String,OpenLights>>>=const{RefCell::new(None)};
}

/// Rejestracja obejmuje także modele sterowane wyłącznie ręcznie, których
/// nie wolno samoczynnie dołączać do wspólnego RGB.
pub fn register_direct(instance: &str, open: OpenLights) {
    if instance.trim().is_empty() {
        return;
    }
    DETECTED.with_borrow_mut(|pending| {
        if let Some(pending) = pending {
            pending.insert(instance.to_ascii_lowercase(), open);
        }
    });
}

fn route(
    id: &'static str,
    rgb: Option<RgbSupport>,
    shared: bool,
    registered: Option<OpenLights>,
) -> Option<Route> {
    if let Some(open) = registered {
        return Some(Route::Direct(id, open));
    }
    if !shared {
        return None;
    }
    Some(match rgb? {
        RgbSupport::Controller(hardware) => Route::Managed(hardware.family),
        RgbSupport::Direct(open) | RgbSupport::Yielding(open, _) => Route::Direct(id, open),
        RgbSupport::Engine(_) | RgbSupport::Embedded => Route::Independent,
    })
}

fn claim(routes: &mut Routes, id: String, route: Route) {
    routes
        .entry(id)
        .and_modify(|previous| {
            if matches!(previous, Route::Managed(_)) && !matches!(route, Route::Managed(_)) {
                *previous = route;
            }
        })
        .or_insert(route);
}

pub(crate) fn scan_routes(
    entries: &'static [Integration],
    hardware: &HardwareSnapshot,
) -> Vec<Report> {
    let mut reports = Vec::new();
    let mut routes = Routes::new();
    for entry in entries {
        DETECTED.set(Some(BTreeMap::new()));
        let found = (entry.detect)(hardware);
        let direct = DETECTED.take().unwrap_or_default();
        for device in found {
            if !entry.devices.contains(&device.kind) || device.name.trim().is_empty() {
                continue;
            }
            if let Some(instance) = device.instance.as_deref().filter(|s| !s.trim().is_empty()) {
                let key = instance.to_ascii_lowercase();
                if let Some(owner) = route(
                    entry.id,
                    entry.rgb,
                    device.shared_rgb,
                    direct.get(&key).copied(),
                ) {
                    claim(&mut routes, key, owner);
                }
            }
            reports.push(Report { entry, device });
        }
    }
    // Publikujemy dopiero kompletny skan. Znikają również nieaktualne
    // rezerwacje po odłączeniu lub zmianie trybu odbiornika.
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = routes;
    reports
}

fn owner(instance: &str) -> Option<Route> {
    CURRENT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(&instance.to_ascii_lowercase())
        .copied()
}

#[cfg(windows)]
pub(crate) fn claimed(instance: &str) -> bool {
    owner(instance).is_some()
}

pub(crate) fn native(instance: &str) -> bool {
    matches!(
        owner(instance),
        Some(Route::Direct(..) | Route::Independent)
    )
}

fn unclaimed(instance: &str) -> bool {
    #[cfg(windows)]
    {
        !crate::windows_devices::owns(instance)
    }
    #[cfg(not(windows))]
    {
        let _ = instance;
        true
    }
}

pub(crate) fn sdk_allowed(instance: &str, family: Family) -> bool {
    if let Some(r) = owner(instance) {
        return r.accepts_sdk(family);
    }
    unclaimed(instance)
}

pub(crate) fn direct_allowed(instance: &str, integration: &str) -> bool {
    match owner(instance) {
        Some(Route::Direct(id, _)) => id == integration,
        Some(_) => false,
        None => unclaimed(instance),
    }
}

pub(crate) fn open_native(instance: &str) -> Option<crate::DirectLights> {
    let Route::Direct(_, open) = owner(instance)? else {
        return None;
    };
    open(instance)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn absent(_: &str) -> Option<crate::DirectLights> {
        None
    }

    #[test]
    fn recognition_does_not_claim_lights_and_manual_effects_do() {
        let support = Some(RgbSupport::Direct(absent));
        assert!(route("mouse", support, false, None).is_none());
        assert!(matches!(
            route("mouse", support, false, Some(absent)),
            Some(Route::Direct("mouse", _))
        ));
        assert!(matches!(
            route("mouse", support, true, None),
            Some(Route::Direct("mouse", _))
        ));
        assert!(route("mouse", None, true, None).is_none());
    }

    #[test]
    fn a_native_driver_wins_in_both_scan_orders_only_for_its_instance() {
        let sdk = Route::Managed(Family::Razer);
        let direct = Route::Direct("razer", absent);
        for order in [[sdk, direct], [direct, sdk]] {
            let mut routes = Routes::new();
            for entry in order {
                claim(&mut routes, "a".into(), entry);
            }
            claim(&mut routes, "b".into(), sdk);
            assert!(!routes["a"].accepts_sdk(Family::Razer));
            assert!(routes["b"].accepts_sdk(Family::Razer));
            assert!(!routes["b"].accepts_sdk(Family::Asus));
        }
    }

    #[test]
    fn native_outputs_keep_empty_ports_and_use_physical_offsets() {
        use ngine_core::lights::argb::Port;
        let ports = [
            Port::new("one", "LED", 12, 0, 20),
            Port::new("two", "LED", 0, 0, 20),
            Port::new("three", "", 3, 0, 20),
        ];
        let zones = super::super::physical_zones(&ports, &[12, 0, 3]);
        assert_eq!(zones[1].name, "LED #2");
        assert_eq!(zones[1].count, 0);
        assert_eq!(zones[2].start, 12);
        assert_eq!(zones[2].name, "LED 3");
    }
}
