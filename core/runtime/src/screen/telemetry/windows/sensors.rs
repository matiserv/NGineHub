//! Optional local WMI publishers. ACPI thermal zones do not identify
//! the CPU package, so they are not substituted for its measurement.
use ::windows::{
    Win32::System::{
        Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        Variant::{VARIANT, VariantToDouble},
        Wmi::{IWbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator},
    },
    core::{BSTR, w},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Query {
    retry: Option<Instant>,
}
impl Query {
    pub fn read(&mut self) -> Option<f64> {
        if self.retry.is_some_and(|t| t > Instant::now()) {
            return None;
        }
        let result = measure();
        self.retry = result
            .is_none()
            .then(|| Instant::now() + Duration::from_secs(30));
        result
    }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
fn measure() -> Option<f64> {
    // SAFETY: all COM references are bounded by the current worker apartment.
    // Only the two local, read-only temperature providers below are queried.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let _apartment = Apartment;
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let empty = BSTR::new();
        let query = BSTR::from(
            "SELECT Value FROM Sensor WHERE SensorType='Temperature' AND (Name='CPU Package' OR Name='CPU Core (Tctl/Tdie)' OR Name='CPU (Tctl/Tdie)')",
        );
        for namespace in [r"ROOT\LibreHardwareMonitor", r"ROOT\OpenHardwareMonitor"] {
            let Ok(service) = locator.ConnectServer(
                &BSTR::from(namespace),
                &empty,
                &empty,
                &empty,
                0,
                &empty,
                None,
            ) else {
                continue;
            };
            let Ok(results) = service.ExecQuery(
                &BSTR::from("WQL"),
                &query,
                WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_FORWARD_ONLY,
                None,
            ) else {
                continue;
            };
            let mut rows = [None];
            let mut count = 0;
            if results.Next(200, &mut rows, &mut count).is_err() || count != 1 {
                continue;
            }
            let Some(sensor) = rows[0].take() else {
                continue;
            };
            let mut value = VARIANT::default();
            if sensor.Get(w!("Value"), 0, &mut value, None, None).is_ok()
                && let Ok(c) = VariantToDouble(&value)
                && c > 0.
                && c <= 150.
            {
                return Some(c);
            }
        }
        None
    }
}
