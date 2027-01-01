//! Studio i ruchome efekty w urządzeniach, które zapisują każdy kolor
//! w trwałej pamięci. Zgodę daje użytkownik na stronie urządzenia, osobno dla
//! każdej sztuki. Bez niej zachowują się jak dotąd.
use crate::{DetectedDevice, DirectLights, Inventory, Report, RgbSupport, device_panel::Device};
use gpui::App;
use ngine_core::{
    device::Connection,
    layout::Element,
    lights::{
        self, Canvas,
        stored::{self, Gentle},
        wear::{self, Row},
    },
    trace,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, PoisonError},
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Grant {
    /// `false`, gdy trzeba już tylko oddać światła sprzed cofnięcia zgody.
    pub allowed: bool,
    /// Brak, gdy kolory umie wysłać sterownik marki.
    pub canvas: Option<Canvas>,
}

/// Według `lights::key`.
pub(crate) type Grants = Arc<BTreeMap<String, Grant>>;

pub(crate) fn key(device: &DetectedDevice) -> Option<String> {
    let instance = device.instance.as_deref();
    let instance = instance.filter(|id| !id.trim().is_empty())?;
    Some(lights::key(device.kind.art(), instance))
}

/// Dołącza do wspólnego RGB urządzenia, na które zgodził się użytkownik.
pub(crate) fn sign(reports: &mut [Report]) -> Grants {
    let rows = wear::all().unwrap_or_else(|error| {
        trace::error("rgb", format_args!("consents not read: {error}"));
        BTreeMap::new()
    });
    sign_with(reports, &rows)
}

fn sign_with(reports: &mut [Report], rows: &BTreeMap<String, Row>) -> Grants {
    let mut grants = BTreeMap::new();
    for Report { entry, device } in reports {
        let can_open = entry.controls.is_some() || entry.rgb.is_some_and(RgbSupport::is_direct);
        // Model, który przyjmuje kolory bez zapisu, nie potrzebuje zgody.
        if device.shared_rgb || !can_open {
            continue;
        }
        let Some((key, row)) = key(device).and_then(|key| rows.get_key_value(&key)) else {
            continue;
        };
        if row.allowed || row.is_owed() {
            device.shared_rgb = row.allowed;
            let grant = Grant {
                allowed: row.allowed,
                canvas: row.canvas.clone(),
            };
            grants.insert(key.clone(), grant);
        }
    }
    grants.into()
}

/// Listy urządzeń powstają w wątku okna, a światła otwiera osobny wątek.
static CONNECTIONS: Mutex<BTreeMap<String, Arc<dyn Connection>>> = Mutex::new(BTreeMap::new());

pub(crate) fn collect(inventory: &Inventory, cx: &App) {
    let mut found = BTreeMap::new();
    let mut asked = Vec::new();
    for report in &inventory.reports {
        let is_granted = key(&report.device).is_some_and(|k| inventory.grants.contains_key(&k));
        let id = report.entry.id;
        let Some(controls) = report.entry.controls.filter(|_| is_granted) else {
            continue;
        };
        if asked.contains(&id) {
            continue;
        }
        asked.push(id);
        for device in controls(cx) {
            let key = lights::key(device.kind.art(), &device.instance);
            if let Some(connection) = device.connection
                && inventory.grants.contains_key(&key)
            {
                found.insert(key, connection);
            }
        }
    }
    *CONNECTIONS.lock().unwrap_or_else(PoisonError::into_inner) = found;
}

/// Światła trzymane w pamięci urządzenia. Testy podstawiają własne.
#[derive(Clone, Copy)]
pub(crate) struct Memory {
    pub open: fn(Element, &str) -> Option<DirectLights>,
    pub is_owed: fn(Element, &str) -> bool,
}

pub(crate) const MEMORY: Memory = Memory { open, is_owed };

fn open(part: Element, instance: &str) -> Option<DirectLights> {
    let connection = {
        let all = CONNECTIONS.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(&lights::key(part, instance)).cloned()?
    };
    let (shape, output) = stored::open(part, instance, connection)?;
    Some(DirectLights {
        element: part,
        shape,
        output,
    })
}

/// Sterownik marki, którego kolory zostają w pamięci, zwalnia tak samo.
pub(crate) fn gentle(lights: DirectLights) -> DirectLights {
    DirectLights {
        output: Box::new(Gentle(lights.output)),
        ..lights
    }
}

/// W urządzeniu mogły zostać nasze kolory.
fn is_owed(part: Element, instance: &str) -> bool {
    let rows = wear::all().unwrap_or_default();
    let row = rows.get(&lights::key(part, instance));
    row.is_some_and(Row::is_owed)
}

/// Strona widzi światła użytkownika, a nie klatkę, która właśnie leci.
pub(crate) fn attach(device: &mut Device, cx: &App) {
    let key = lights::key(device.kind.art(), &device.instance);
    let inventory = cx.try_global::<Inventory>();
    if let Some(grant) = inventory.and_then(|inventory| inventory.grants.get(&key)) {
        attach_grant(device, grant);
    }
}

fn attach_grant(device: &mut Device, grant: &Grant) {
    let element = device.kind.art();
    if grant.allowed {
        if let Some(lights) = &mut device.lights {
            lights.still = false;
        } else if let (Some(canvas), Some(connection)) = (&grant.canvas, &device.connection) {
            device.lights = Some(canvas.shape(element, connection.as_ref()).into());
        }
    }
    if grant.canvas.is_some() {
        let connection = device.connection.take();
        device.connection = connection.map(|c| stored::guard(element, &device.instance, c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeviceKind, Integration, devices::tests::FIXTURE};
    use ngine_core::{
        device::{Error, Settings},
        lights::Shape,
    };

    const WITH_PAGE: Integration = Integration {
        controls: Some(|_| Vec::new()),
        ..FIXTURE
    };

    struct Silent;

    impl Connection for Silent {
        fn read(&self) -> Result<Settings, Error> {
            Err(Error::Asleep)
        }
        fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
            Err(Error::Asleep)
        }
    }

    fn report(entry: &'static Integration, id: &str, shared_rgb: bool) -> Report {
        Report {
            entry,
            device: DetectedDevice {
                kind: DeviceKind::Mouse,
                name: "Mysz".into(),
                shared_rgb,
                instance: Some(id.into()),
            },
        }
    }

    fn rows(json: &str) -> BTreeMap<String, Row> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn only_a_consented_device_joins_the_shared_lighting() {
        let rows = rows(
            r#"{"mouse/a":{"allowed":true,"canvas":"whole"},
                "mouse/b":{"allowed":false},
                "mouse/live":{"allowed":true,"canvas":"whole"},
                "mouse/closed":{"allowed":true,"canvas":"whole"}}"#,
        );
        let mut reports = vec![
            report(&WITH_PAGE, "A", false),
            report(&WITH_PAGE, "b", false),
            report(&WITH_PAGE, "c", false),
            report(&WITH_PAGE, "live", true),
            report(&FIXTURE, "closed", false),
        ];
        let grants = sign_with(&mut reports, &rows);
        let shared: Vec<_> = reports.iter().map(|r| r.device.shared_rgb).collect();
        assert_eq!(shared, [true, false, false, true, false]);
        assert_eq!(grants.keys().collect::<Vec<_>>(), ["mouse/a"]);
    }

    #[test]
    fn consent_unlocks_moving_effects_on_the_page() {
        let device = |lights| Device {
            kind: DeviceKind::Mouse,
            name: "Mysz".into(),
            instance: "a".into(),
            connection: Some(Arc::new(Silent)),
            lights,
            note: String::new(),
        };
        let mut grant = Grant {
            allowed: true,
            canvas: Some(Canvas::Whole),
        };
        let mut dark = device(None);
        attach_grant(&mut dark, &grant);
        let lights = dark.lights.unwrap();
        assert_eq!(lights.shape, Shape::line(Element::Mouse, 1));
        assert!(!lights.still);

        let mut still = device(Some(crate::device_panel::Lights {
            still: true,
            ..Shape::line(Element::Mouse, 2).into()
        }));
        attach_grant(&mut still, &grant);
        let lights = still.lights.unwrap();
        assert!(!lights.still && lights.shape.spots().len() == 2);

        grant.allowed = false;
        let mut refused = device(None);
        attach_grant(&mut refused, &grant);
        assert!(refused.lights.is_none() && refused.connection.is_some());
    }
}
