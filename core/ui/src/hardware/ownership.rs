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
        matches!(self, Self::Managed(f) if f == family)
    }

    fn priority(self) -> u8 {
        match self {
            Self::Managed(Family::RgbNgine) => 0,
            Self::Managed(_) => 1,
            Self::Direct(..) | Self::Independent => 2,
        }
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
            if route.priority() > previous.priority() {
                *previous = route;
            }
        })
        .or_insert(route);
}

pub(crate) fn scan_routes(
    entries: &'static [Integration],
    hardware: &HardwareSnapshot,
    discovered: Option<&[super::Identified]>,
) -> Vec<Report> {
    let active = entries.iter().filter(|entry| {
        !super::is_rgbngine(entry)
            || (crate::login::allows(entry.id) && ngine_core::openrgb::usb::enabled())
    });
    let (routes, reports) = collect_routes(active, hardware, discovered.unwrap_or_default());
    // Publikujemy dopiero kompletny skan. Znikają również nieaktualne
    // rezerwacje po odłączeniu lub zmianie trybu odbiornika.
    // A diagnostic scan has no SDK snapshot. It must not revoke live routes.
    if discovered.is_some() {
        *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = routes;
    }
    reports
}

fn collect_routes(
    entries: impl Iterator<Item = &'static Integration>,
    hardware: &HardwareSnapshot,
    discovered: &[super::Identified],
) -> (Routes, Vec<Report>) {
    let mut reports = Vec::new();
    let mut routes = Routes::new();
    let mut fallback = None;
    for entry in entries {
        if super::is_rgbngine(entry) {
            fallback = Some(entry);
        }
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
    if let Some(entry) = fallback {
        merge_sdk(&mut routes, &mut reports, entry, discovered, hardware);
    }
    // Sterownik ręczny nie ma shared_rgb, lecz nadal zajmuje diody.
    // Dopiero po ostatnim detektorze wiemy, czy wolno dołączyć rgbNgine.
    reports.retain(|report| {
        !super::is_rgbngine(report.entry)
            || report.device.instance.as_ref().is_some_and(|id| {
                routes
                    .get(&id.to_ascii_lowercase())
                    .is_some_and(|route| route.accepts_sdk(Family::RgbNgine))
            })
    });
    (routes, reports)
}

// A receiver can expose separate, natively managed slots as "parent:slot".
// A generic controller for the receiver must not own the same hardware.
fn physical(id: &str) -> &str {
    id.split_once(':')
        .filter(|(parent, _)| parent.len() == 32 && parent.bytes().all(|c| c.is_ascii_hexdigit()))
        .map_or(id, |(parent, _)| parent)
}

fn merge_sdk(
    routes: &mut Routes,
    reports: &mut Vec<Report>,
    entry: &'static Integration,
    discovered: &[super::Identified],
    hardware: &HardwareSnapshot,
) {
    for target in discovered {
        let Some(id) = target.instance.as_deref().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let kind = target.kind();
        let same = |other: &str| physical(other).eq_ignore_ascii_case(id);
        if routes.keys().any(|key| same(key)) {
            continue;
        }
        let name = target.device.name.trim();
        let card = reports
            .iter()
            .filter(|r| r.device.instance.as_deref().is_some_and(same))
            .collect::<Vec<_>>();
        let mut matches = card.iter().filter(|r| r.device.kind == kind);
        if !card.is_empty()
            && (matches
                .next()
                .is_none_or(|r| r.device.instance.as_deref() != Some(id))
                || matches.next().is_some()
                || !target.paintable)
        {
            continue;
        }
        // Some SDK transports report only a model label. If such a result
        // also names a dedicated card, it is not evidence of another unit.
        // Never collapse two *resolved* USB parents by their display names.
        if card.is_empty()
            && reports.iter().any(|r| {
                if super::is_rgbngine(r.entry) || r.device.kind != kind {
                    return false;
                }
                let known = r.device.name.trim();
                let short = |text: &str| text.to_ascii_lowercase();
                let alias = known.eq_ignore_ascii_case(name)
                    || short(name)
                        .strip_prefix(&short(&target.device.vendor))
                        .is_some_and(|s| s.trim().eq_ignore_ascii_case(known));
                alias
                    && (r.device.instance.is_none()
                        || !hardware.usb().iter().any(|usb| usb.id == id))
            })
        {
            continue;
        }
        claim(
            routes,
            id.to_ascii_lowercase(),
            Route::Managed(Family::RgbNgine),
        );
        let label = if name.is_empty() { kind.label() } else { name };
        reports.push(Report {
            entry,
            device: crate::DetectedDevice {
                instance: Some(id.to_owned()),
                kind,
                name: label
                    .chars()
                    .filter(|c| !c.is_control())
                    .scan(0usize, |n, c| {
                        *n += c.len_utf8();
                        (*n <= 240).then_some(c)
                    })
                    .collect(),
                shared_rgb: target.paintable,
            },
        });
    }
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
    if family == Family::RgbNgine && !ngine_core::openrgb::usb::enabled() {
        return false;
    }
    allows_sdk(owner(instance), instance, family)
}

fn allows_sdk(owner: Option<Route>, instance: &str, family: Family) -> bool {
    match owner {
        Some(route) => route.accepts_sdk(family),
        // Po wyłączeniu modułu lub odłączeniu sprzętu lista kontrolerów
        // z poprzedniego skanu nie daje już zgody na wysyłkę.
        None => family != Family::RgbNgine && unclaimed(instance),
    }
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
    use crate::devices::tests::{DPI, USB_RGB, mouse};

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
    fn dedicated_and_manual_lighting_precede_generic_usb_in_either_order() {
        let generic = Route::Managed(Family::RgbNgine);
        for preferred in [
            Route::Managed(Family::Razer),
            Route::Managed(Family::CoolerMaster),
            Route::Direct("native", absent),
            Route::Independent,
        ] {
            for order in [[generic, preferred], [preferred, generic]] {
                let mut routes = Routes::new();
                for entry in order {
                    claim(&mut routes, "a".into(), entry);
                }
                claim(&mut routes, "b".into(), generic);
                assert!(!routes["a"].accepts_sdk(Family::RgbNgine));
                assert!(routes["b"].accepts_sdk(Family::RgbNgine));
                if let Route::Managed(family) = preferred {
                    assert!(routes["a"].accepts_sdk(family));
                }
            }
        }
    }

    #[test]
    fn a_fresh_scan_revokes_the_generic_driver_without_losing_mouse_settings() {
        const GENERIC: Integration = Integration {
            detect: |_| vec![mouse(&USB_RGB, "a").device, mouse(&USB_RGB, "b").device],
            ..USB_RGB
        };
        const CONTROLS: Integration = Integration {
            detect: |_| {
                register_direct("A", absent);
                vec![mouse(&DPI, "a").device, mouse(&DPI, "b").device]
            },
            ..DPI
        };
        let hw = HardwareSnapshot::default();
        for order in [[&GENERIC, &CONTROLS], [&CONTROLS, &GENERIC]] {
            let (routes, reports) = collect_routes(order.into_iter(), &hw, &[]);
            assert!(matches!(routes["a"], Route::Direct(_, _)));
            assert!(allows_sdk(routes.get("b").copied(), "b", Family::RgbNgine));
            let inventory = crate::devices::tests::organize(reports);
            assert_eq!(inventory.reports.len(), 2);
            assert!(!inventory.reports[0].device.shared_rgb);
            assert!(inventory.reports[1].device.shared_rgb);
            assert_eq!(inventory.rgb_outputs.len(), 1);
        }
        let (routes, reports) = collect_routes([&CONTROLS].into_iter(), &hw, &[]);
        assert!(!allows_sdk(routes.get("b").copied(), "b", Family::RgbNgine));
        assert_eq!(reports.len(), 2);
        assert!(reports.iter().all(|report| !report.device.shared_rgb));
        let (empty, _) = collect_routes(std::iter::empty(), &hw, &[]);
        assert!(!allows_sdk(empty.get("a").copied(), "a", Family::RgbNgine));
    }

    fn sdk(id: &str) -> super::super::Identified {
        let Some(RgbSupport::Controller(h)) = USB_RGB.rgb else {
            unreachable!()
        };
        h.identify_for_test(ngine_core::openrgb::Found {
            device: ngine_core::openrgb::Controller {
                name: "Generic mouse".into(),
                location: id.into(),
                kind: 6,
                leds: 2,
                ..Default::default()
            },
            digital: None,
            zones: vec![],
            positions: vec![],
            paintable: true,
            has_effects: true,
        })
        .unwrap()
    }

    #[test]
    fn live_sdk_inventory_keeps_one_card_and_one_writer_per_parent() {
        const BRAND: Integration = Integration {
            detect: |_| {
                register_direct("a", absent);
                vec![mouse(&DPI, "a").device, mouse(&DPI, "b").device]
            },
            ..DPI
        };
        let snapshot = HardwareSnapshot::default();
        for order in [[&USB_RGB, &BRAND], [&BRAND, &USB_RGB]] {
            let (routes, reports) = collect_routes(
                order.into_iter(),
                &snapshot,
                &[sdk("a"), sdk("b"), sdk("c")],
            );
            let inventory = crate::devices::tests::organize(reports);
            assert_eq!(inventory.reports.len(), 3);
            assert_eq!(inventory.rgb_outputs.len(), 1);
            assert_eq!(
                inventory.rgb_outputs[0].device.instance.as_deref(),
                Some("b")
            );
            assert!(matches!(routes["a"], Route::Direct(..)));
            assert!(routes["b"].accepts_sdk(Family::RgbNgine));
            assert!(routes["c"].accepts_sdk(Family::RgbNgine));
            assert_eq!(inventory.lighting().count(), 3);
        }
    }

    #[test]
    fn a_dedicated_sdk_owner_and_receiver_slots_block_the_generic_output() {
        const BRAND: Integration = Integration {
            id: "dedicated",
            detect: |_| {
                vec![
                    mouse(&USB_RGB, "a").device,
                    mouse(&USB_RGB, "0123456789abcdef0123456789abcdef:2").device,
                ]
            },
            rgb: Some(RgbSupport::Controller(super::super::Hardware {
                family: Family::Razer,
                read: || Ok(Vec::new()),
                matches: |_| true,
                position: |_| ngine_core::layout::Element::Mouse,
                instance: |_| None,
            })),
            ..DPI
        };
        let snapshot = HardwareSnapshot::default();
        let mut preset = sdk("unknown");
        preset.paintable = false;
        let (routes, reports) = collect_routes(
            [&USB_RGB, &BRAND].into_iter(),
            &snapshot,
            &[sdk("a"), sdk("0123456789abcdef0123456789abcdef"), preset],
        );
        let inventory = crate::devices::tests::organize(reports);
        assert_eq!(inventory.reports.len(), 3);
        assert!(inventory.rgb_outputs.is_empty());
        assert!(routes["a"].accepts_sdk(Family::Razer));
        assert!(!routes.contains_key("0123456789abcdef0123456789abcdef"));
        let generic = inventory
            .reports
            .iter()
            .filter(|r| r.entry.id == USB_RGB.id)
            .collect::<Vec<_>>();
        assert_eq!(generic.len(), 1);
        assert!(!generic[0].device.shared_rgb);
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
