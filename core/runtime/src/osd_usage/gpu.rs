//! Windows GPU engine and dedicated-memory counters. Aggregate each engine
//! across processes before choosing the busiest one. Per-process allocations
//! can overlap, so the system memory figure must come from the adapter counter.
//! https://devblogs.microsoft.com/directx/gpus-in-the-task-manager/
use super::{Metric, Snapshot, Usage};
use std::collections::{BTreeMap, HashMap};
use windows::{
    Win32::{
        Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1},
        System::Performance::*,
    },
    core::{PCWSTR, w},
};

#[derive(Default)]
pub(super) struct Graphics {
    query: Option<Query>,
    factory: Option<IDXGIFactory1>,
    capacity: BTreeMap<u64, u64>,
}

impl Graphics {
    pub fn read(&mut self, pid: u32, grouped_cpu: bool, out: &mut Usage) {
        self.adapters();
        if self.query.is_none() {
            self.query = Query::open(grouped_cpu, out.game.ram.is_none());
        }
        let mut sample = Sample::default();
        if let Some(q) = &self.query {
            // SAFETY: this worker owns the PDH query and all of its counters.
            if unsafe { PdhCollectQueryData(q.handle) } == 0 {
                if grouped_cpu {
                    out.pc.cpu = scalar(q.cpu);
                }
                if out.game.ram.is_none() {
                    out.game.ram = q.private_bytes(pid);
                }
                array(q.engines, |name, value| sample.engine(pid, name, value));
                array(q.adapter, |name, value| sample.memory(None, name, value));
                array(q.process, |name, value| {
                    sample.memory(Some(pid), name, value)
                });
            }
        }
        sample.apply(&self.capacity, out);
        // HWiNFO/NVML report no adapter identity. Only use the shared reading
        // when there is no ambiguity about which GPU it represents.
        if self.capacity.len() == 1
            && out.pc.gpu.is_none()
            && sample.cards.len() <= 1
            && sample
                .cards
                .keys()
                .all(|k| self.capacity.contains_key(&k.luid))
        {
            out.pc.gpu = Snapshot::sample([Metric::GpuLoad])
                .gpu
                .filter(|n| (0. ..=100.).contains(n));
        }
    }

    fn adapters(&mut self) {
        // SAFETY: DXGI objects remain on this worker. Invalidate the LUID map
        // on a driver restart or display-adapter change.
        unsafe {
            if self
                .factory
                .as_ref()
                .is_some_and(|factory| factory.IsCurrent().as_bool())
            {
                return;
            }
            self.capacity.clear();
            self.factory = CreateDXGIFactory1().ok();
            let Some(factory) = &self.factory else { return };
            for index in 0..64 {
                let Ok(adapter) = factory.EnumAdapters1(index) else {
                    break;
                };
                let Ok(desc) = adapter.GetDesc1() else {
                    continue;
                };
                if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                    continue;
                }
                let luid = u64::from(desc.AdapterLuid.HighPart as u32) << 32
                    | u64::from(desc.AdapterLuid.LowPart);
                self.capacity.insert(luid, desc.DedicatedVideoMemory as u64);
            }
        }
    }
}

struct Query {
    handle: PDH_HQUERY,
    engines: Option<PDH_HCOUNTER>,
    adapter: Option<PDH_HCOUNTER>,
    process: Option<PDH_HCOUNTER>,
    cpu: Option<PDH_HCOUNTER>,
    legacy: Option<(PDH_HCOUNTER, PDH_HCOUNTER)>,
}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: close once, releasing the counters with their parent.
        unsafe {
            PdhCloseQuery(self.handle);
        }
    }
}

impl Query {
    /// Old Windows builds without PROCESS_MEMORY_COUNTERS_EX2 expose the
    /// private working set through PDH. Match the exact instance including
    /// "#n" by PID in the same collection, never by executable name alone.
    fn private_bytes(&self, pid: u32) -> Option<u64> {
        let (ids, memory) = self.legacy?;
        let mut matches = Vec::new();
        array(Some(ids), |name, n| {
            if n == f64::from(pid) {
                matches.push(name.to_owned());
            }
        });
        let [instance] = matches.as_slice() else {
            return None;
        };
        let mut ram = None;
        array(Some(memory), |name, n| {
            if name == instance {
                ram = bytes(n);
            }
        });
        ram
    }

    fn open(grouped_cpu: bool, legacy: bool) -> Option<Self> {
        let mut handle = PDH_HQUERY::default();
        // SAFETY: null source means live local counters. Static paths are
        // terminated UTF-16. Individual counters may be unavailable.
        unsafe {
            if PdhOpenQueryW(None, 0, &mut handle) != 0 {
                return None;
            }
            let add = |path: PCWSTR| {
                let mut counter = PDH_HCOUNTER::default();
                (PdhAddEnglishCounterW(handle, path, 0, &mut counter) == 0).then_some(counter)
            };
            Some(Self {
                handle,
                engines: add(w!("\\GPU Engine(*)\\Utilization Percentage")),
                adapter: add(w!("\\GPU Adapter Memory(*)\\Dedicated Usage")),
                process: add(w!("\\GPU Process Memory(*)\\Dedicated Usage")),
                legacy: if legacy {
                    add(w!("\\Process(*)\\ID Process"))
                        .zip(add(w!("\\Process(*)\\Working Set - Private")))
                } else {
                    None
                },
                cpu: if grouped_cpu {
                    add(w!("\\Processor Information(_Total)\\% Processor Time"))
                } else {
                    None
                },
            })
        }
    }
}

fn reading(v: PDH_FMT_COUNTERVALUE) -> Option<f64> {
    if !matches!(v.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
        return None;
    }
    // SAFETY: both PDH callers request PDH_FMT_DOUBLE and checked success.
    let n = unsafe { v.Anonymous.doubleValue };
    (n.is_finite() && n >= 0.).then_some(n)
}

fn bytes(n: f64) -> Option<u64> {
    ((0.0..=9_007_199_254_740_992.0).contains(&n) && n.fract() == 0.0).then_some(n as u64)
}

fn scalar(counter: Option<PDH_HCOUNTER>) -> Option<f64> {
    let mut value = PDH_FMT_COUNTERVALUE::default();
    // SAFETY: the query outlives this call and value is writable.
    if unsafe { PdhGetFormattedCounterValue(counter?, PDH_FMT_DOUBLE, None, &mut value) } != 0 {
        return None;
    }
    reading(value).filter(|n| *n <= 100.)
}

fn array(counter: Option<PDH_HCOUNTER>, mut visit: impl FnMut(&str, f64)) {
    let Some(counter) = counter else { return };
    // A provider can change its instance count between sizing and collection.
    // Retry from a zero-sized probe instead of trusting a stale byte count.
    for _ in 0..2 {
        let (mut bytes, mut count) = (0, 0);
        // SAFETY: sizing call with no output buffer.
        if unsafe {
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None)
        } != PDH_MORE_DATA
            || !(1..=16 * 1024 * 1024).contains(&bytes)
        {
            return;
        }
        let len = (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
        let mut items = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); len];
        // SAFETY: allocate the entire reported buffer, including trailing
        // names, with the alignment of the array elements.
        let result = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                Some(items.as_mut_ptr()),
            )
        };
        if result == PDH_MORE_DATA {
            continue;
        }
        if result != 0 || count as usize > items.len() {
            return;
        }
        for item in &items[..count as usize] {
            let Some(value) = reading(item.FmtValue) else {
                continue;
            };
            if !item.szName.is_null() {
                // SAFETY: successful array calls return NUL-terminated names
                // valid for the lifetime of the backing allocation.
                if let Ok(name) = unsafe { item.szName.to_string() } {
                    visit(&name, value);
                }
            }
        }
        return;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Adapter {
    luid: u64,
    physical: u32,
}

fn instance(name: &str) -> Option<(Option<u32>, Adapter, Option<u32>)> {
    let (pid, name) = if let Some(key) = name.strip_prefix("pid_") {
        let (pid, rest) = key.split_once('_')?;
        (Some(pid.parse().ok()?), rest)
    } else {
        (None, name)
    };
    let (high, rest) = name.strip_prefix("luid_0x")?.split_once("_0x")?;
    let (low, rest) = rest.split_once("_phys_")?;
    let luid = u64::from(u32::from_str_radix(high, 16).ok()?) << 32
        | u64::from(u32::from_str_radix(low, 16).ok()?);
    let (physical, engine) = if let Some((physical, rest)) = rest.split_once("_eng_") {
        let (index, kind) = rest.split_once("_engtype_")?;
        if kind.is_empty() || kind.contains('#') {
            return None;
        }
        (physical, Some(index.parse().ok()?))
    } else {
        (rest, None)
    };
    Some((
        pid,
        Adapter {
            luid,
            physical: physical.parse().ok()?,
        },
        engine,
    ))
}

#[derive(Default)]
struct Sample {
    cards: BTreeMap<Adapter, Card>,
}

#[derive(Default)]
struct Card {
    engines: HashMap<u32, f64>,
    game_gpu: Option<f64>,
    vram: Option<u64>,
    game_vram: Option<u64>,
}

impl Sample {
    fn engine(&mut self, pid: u32, name: &str, percent: f64) {
        let Some((Some(owner), key, Some(engine))) = instance(name) else {
            return;
        };
        if !(0. ..=100.).contains(&percent) {
            return;
        }
        let card = self.cards.entry(key).or_default();
        *card.engines.entry(engine).or_default() += percent;
        if owner == pid {
            card.game_gpu = Some(card.game_gpu.unwrap_or_default().max(percent));
        }
    }

    fn memory(&mut self, pid: Option<u32>, name: &str, value: f64) {
        let Some((owner, key, None)) = instance(name) else {
            return;
        };
        let Some(value) = bytes(value) else { return };
        if owner != pid {
            return;
        }
        let card = self.cards.entry(key).or_default();
        if owner.is_some() {
            card.game_vram = Some(value);
        } else {
            card.vram = Some(value);
        }
    }

    fn apply(&self, capacity: &BTreeMap<u64, u64>, data: &mut Usage) {
        let selected = self.cards.iter().max_by(|(_, a), (_, b)| {
            a.game_gpu
                .unwrap_or_default()
                .total_cmp(&b.game_gpu.unwrap_or_default())
                .then_with(|| a.game_vram.cmp(&b.game_vram))
                .then_with(|| a.game_gpu.is_some().cmp(&b.game_gpu.is_some()))
                .then_with(|| a.vram.cmp(&b.vram))
        });
        let Some((key, card)) = selected else {
            if capacity.len() == 1 {
                data.total_vram = capacity.values().copied().next().filter(|n| *n > 0);
            }
            return;
        };
        // One DXGI LUID can refer to a linked set of physical GPUs. Do not
        // assign a combined or unknown capacity to an individual node.
        if key.physical == 0 && self.cards.keys().filter(|k| k.luid == key.luid).count() == 1 {
            data.total_vram = capacity.get(&key.luid).copied().filter(|v| *v > 0);
        }
        data.game.gpu = card.game_gpu;
        data.pc.gpu = card
            .engines
            .values()
            .copied()
            .reduce(f64::max)
            .map(|p| p.min(100.));
        let valid = |n: &u64| data.total_vram.is_none_or(|max| *n <= max);
        data.pc.vram = card.vram.filter(valid);
        // Some Windows drivers can overreport per-process allocations.
        // Reject values above the observed physical adapter usage.
        data.game.vram = card
            .game_vram
            .filter(valid)
            .filter(|&n| data.pc.vram.is_none_or(|used| n <= used));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires local Windows GPU and Process performance counters"]
    fn private_direct3d_process_gpu_and_legacy_working_set() -> windows::core::Result<()> {
        use windows::Win32::Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::Common::*,
        };
        // SAFETY: offscreen test texture. No windows, desktop capture, shared
        // surfaces or application data are involved.
        let (ctx, view) = unsafe {
            let (mut device, mut context, mut texture, mut view) = (None, None, None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                Default::default(),
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.unwrap();
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: 1024,
                    Height: 1024,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut texture),
            )?;
            device.CreateRenderTargetView(&texture.unwrap(), None, Some(&mut view))?;
            (context.unwrap(), view.unwrap())
        };
        let mut monitor = Graphics::default();
        for i in 0..4 {
            // SAFETY: the render target belongs to this test's D3D context.
            unsafe {
                ctx.ClearRenderTargetView(&view, &[0., 0., i as f32 / 4., 1.]);
                ctx.Flush();
            }
            let mut usage = Usage::default();
            monitor.read(std::process::id(), false, &mut usage);
            eprintln!("Offscreen D3D {usage:?}");
            if usage.game.vram.is_some_and(|n| n > 0)
                && usage.game.gpu.is_some()
                && usage.pc.gpu.is_some()
                && usage.game.ram.is_some_and(|n| n > 0)
                && usage.pc.vram.is_some_and(|n| n > 0)
            {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        panic!("no paired process and adapter counters");
    }

    fn card(pid: u32, adapter: u32, engine: u32) -> String {
        format!("pid_{pid}_luid_0x00000000_0x{adapter:08x}_phys_0_eng_{engine}_engtype_3D")
    }

    #[test]
    fn match_the_games_busiest_adapter_for_both_columns() {
        let mut sample = Sample::default();
        let mut data = Usage::default();
        sample.engine(41, &card(41, 1, 1), 2.);
        sample.engine(41, &card(84, 1, 1), 90.);
        sample.engine(41, &card(41, 2, 1), 21.);
        sample.engine(41, &card(41, 2, 2), 18.);
        sample.engine(41, &card(84, 2, 2), 30.);
        sample.memory(None, "luid_0x00000000_0x00000001_phys_0", 1500.);
        sample.memory(None, "luid_0x00000000_0x00000002_phys_0", 1200.);
        sample.memory(Some(41), "pid_41_luid_0x00000000_0x00000002_phys_0", 780.);
        sample.memory(Some(41), "pid_410_luid_0x00000000_0x00000002_phys_0", 880.);
        sample.apply(&BTreeMap::from([(1, 16384), (2, 8192)]), &mut data);
        assert_eq!((data.pc.gpu, data.game.gpu), (Some(48.), Some(21.)));
        assert_eq!(
            (data.pc.vram, data.game.vram, data.total_vram),
            (Some(1200), Some(780), Some(8192))
        );
    }

    #[test]
    fn invalid_counters_are_absent_but_valid_zero_is_visible() {
        let mut sample = Sample::default();
        let mut data = Usage::default();
        let engine = card(42, 1, 4);
        sample.engine(42, &engine, f64::NAN);
        sample.engine(42, &format!("{engine}#1"), 45.);
        sample.engine(42, &engine, 180.);
        sample.memory(Some(42), "pid_42_luid_0x00000000_0x00000001_phys_0", -1.);
        sample.apply(&BTreeMap::new(), &mut data);
        assert_eq!(data, Usage::default());
        sample.engine(42, &engine, 0.);
        sample.memory(Some(42), "pid_42_luid_0x00000000_0x00000001_phys_0", 0.);
        sample.apply(&BTreeMap::new(), &mut data);
        assert_eq!((data.pc.gpu, data.game.gpu), (Some(0.), Some(0.)));
        assert_eq!((data.pc.vram, data.game.vram), (None, Some(0)));
        let invalid = PDH_FMT_COUNTERVALUE {
            CStatus: PDH_CSTATUS_INVALID_DATA,
            ..Default::default()
        };
        assert_eq!(reading(invalid), None);
    }

    #[test]
    fn linked_physical_nodes_never_pool_engine_time_or_invent_capacity() {
        let mut sample = Sample::default();
        let mut data = Usage::default();
        let gpu = card(45, 5, 0);
        sample.engine(45, &gpu, 22.);
        sample.engine(45, &gpu.replace("phys_0", "phys_1"), 35.);
        sample.apply(&BTreeMap::from([(5, 2048)]), &mut data);
        assert_eq!((data.pc.gpu, data.game.gpu), (Some(35.), Some(35.)));
        assert_eq!(data.total_vram, None);
    }
}
