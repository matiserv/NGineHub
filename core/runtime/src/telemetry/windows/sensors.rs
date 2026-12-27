//! Optional local WMI publishers. ACPI thermal zones do not identify
//! the CPU package, so they are not substituted for its measurement.
use ::windows::{
    Win32::System::{
        Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoSetProxyBlanket, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
        },
        Variant::{VARIANT, VariantToDouble},
        Wmi::{
            IWbemLocator, IWbemServices, WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_FORWARD_ONLY,
            WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator,
        },
    },
    core::{BSTR, IUnknown, Param, w},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Query {
    retry: Option<Instant>,
    service: Option<IWbemServices>,
    // Drop the COM references first.
    apartment: Option<Apartment>,
}
impl Query {
    pub fn read(&mut self) -> Option<f64> {
        if self.retry.is_some_and(|t| t > Instant::now()) {
            return None;
        }
        let result = self.measure();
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
fn secure(proxy: impl Param<IUnknown>) -> Option<()> {
    // Only the local, fixed provider namespaces below may impersonate us.
    const WINNT: u32 = 10;
    unsafe {
        CoSetProxyBlanket(
            proxy,
            WINNT,
            0,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    }
    .ok()
}

impl Query {
    fn measure(&mut self) -> Option<f64> {
        // SAFETY: all COM references are bounded by the current worker apartment.
        // Only the two local, read-only temperature providers below are queried.
        unsafe {
            if self.apartment.is_none() {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
                self.apartment = Some(Apartment);
            }
            if let Some(value) = self.service.as_ref().and_then(query) {
                return Some(value);
            }
            self.service = None;
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let empty = BSTR::new();
            for namespace in [r"ROOT\LibreHardwareMonitor", r"ROOT\OpenHardwareMonitor"] {
                let Ok(service) = locator.ConnectServer(
                    &BSTR::from(namespace),
                    &empty,
                    &empty,
                    &empty,
                    WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                    &empty,
                    None,
                ) else {
                    continue;
                };
                if secure(&service).is_some()
                    && let Some(value) = query(&service)
                {
                    self.service = Some(service);
                    return Some(value);
                }
            }
            None
        }
    }
}

fn query(service: &IWbemServices) -> Option<f64> {
    // SAFETY: service and enumerator stay in this thread's COM apartment.
    unsafe {
        let query = BSTR::from(
            "SELECT Value FROM Sensor WHERE SensorType='Temperature' AND (Name='CPU Package' OR Name='CPU Core (Tctl/Tdie)' OR Name='CPU (Tctl/Tdie)')",
        );
        let results = service
            .ExecQuery(
                &BSTR::from("WQL"),
                &query,
                WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_FORWARD_ONLY,
                None,
            )
            .ok()?;
        secure(&results)?;
        let mut rows = [None];
        let mut count = 0;
        if results.Next(200, &mut rows, &mut count).is_err() || count != 1 {
            return None;
        }
        let sensor = rows[0].take()?;
        let mut value = VARIANT::default();
        if sensor.Get(w!("Value"), 0, &mut value, None, None).is_ok()
            && let Ok(c) = VariantToDouble(&value)
            && (0. ..=150.).contains(&c)
        {
            return Some(c);
        }
        None
    }
}
