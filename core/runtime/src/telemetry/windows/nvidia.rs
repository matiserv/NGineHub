//! Optional utilization and temperature from the installed display driver.
use super::Snapshot;
use ::windows::{
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{s, w},
};
use std::ffi::c_void;
type Device = *mut c_void;
type Shutdown = unsafe extern "C" fn() -> i32;
type ByIndex = unsafe extern "C" fn(u32, *mut Device) -> i32;
type Load = unsafe extern "C" fn(Device, *mut [u32; 2]) -> i32;
type Memory = unsafe extern "C" fn(Device, *mut [u64; 3]) -> i32;
type Temperature = unsafe extern "C" fn(Device, u32, *mut u32) -> i32;
type Symbol = unsafe extern "system" fn() -> isize;
pub(super) struct Nvml {
    module: HMODULE,
    device: Device,
    shutdown: Option<Shutdown>,
    utilization: Option<Load>,
    temperature: Option<Temperature>,
    memory: Option<Memory>,
}
impl Nvml {
    pub fn open() -> Option<Self> {
        // SAFETY: resolve only documented NVML symbols from System32, keep
        // the module loaded for their entire lifetime and balance init/exit.
        unsafe {
            let module = LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let mut api = Self {
                module,
                device: std::ptr::null_mut(),
                shutdown: None,
                utilization: None,
                temperature: None,
                memory: None,
            };
            let init =
                std::mem::transmute::<Symbol, Shutdown>(GetProcAddress(module, s!("nvmlInit_v2"))?);
            let stop = std::mem::transmute::<Symbol, Shutdown>(GetProcAddress(
                module,
                s!("nvmlShutdown"),
            )?);
            let select = std::mem::transmute::<Symbol, ByIndex>(GetProcAddress(
                module,
                s!("nvmlDeviceGetHandleByIndex_v2"),
            )?);
            if init() != 0 {
                return None;
            }
            api.shutdown = Some(stop);
            if select(0, &mut api.device) != 0 || api.device.is_null() {
                return None;
            }
            api.utilization = GetProcAddress(module, s!("nvmlDeviceGetUtilizationRates"))
                .map(|f| std::mem::transmute::<Symbol, Load>(f));
            api.temperature = GetProcAddress(module, s!("nvmlDeviceGetTemperature"))
                .map(|f| std::mem::transmute::<Symbol, Temperature>(f));
            api.memory = GetProcAddress(module, s!("nvmlDeviceGetMemoryInfo"))
                .map(|f| std::mem::transmute::<Symbol, Memory>(f));
            Some(api)
        }
    }
    pub fn sample(&self, out: &mut Snapshot) -> bool {
        let mut valid = false;
        let mut memory = [0; 3];
        // nvmlMemory_t contains total, free and used byte counts.
        if self
            .memory
            .is_some_and(|f| unsafe { f(self.device, &mut memory) } == 0)
            && memory[0] > 0
            && memory[2] <= memory[0]
        {
            out.gpu_memory = Some(memory[2] as f64 * 100. / memory[0] as f64);
            valid = true;
        }
        let mut percent = [0; 2];
        let mut degrees = 0;
        if out.gpu.is_none()
            && self
                .utilization
                .is_some_and(|f| unsafe { f(self.device, &mut percent) } == 0)
            && percent[0] <= 100
        {
            out.gpu = Some(percent[0] as f64);
            valid = true;
        }
        if out.gpu_temp.is_none()
            && self
                .temperature
                .is_some_and(|f| unsafe { f(self.device, 0, &mut degrees) } == 0)
            && degrees < 160
        {
            out.gpu_temp = Some(degrees as f64);
            valid = true;
        }
        valid
    }
}
impl Drop for Nvml {
    fn drop(&mut self) {
        unsafe {
            if let Some(stop) = self.shutdown {
                stop();
            }
            let _ = FreeLibrary(self.module);
        }
    }
}
