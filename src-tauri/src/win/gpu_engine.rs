//! GPU use per process and per adapter from the "GPU Engine" and "GPU Adapter Memory" performance counters, the
//! same source as Task Manager's GPU column and graphs. Readable without admin, and for every adapter, including
//! integrated graphics the sensor helper can't read without its driver.

use std::collections::HashMap;

use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::core::PCWSTR;

use super::wide;

const PDH_MORE_DATA: u32 = 0x8000_07D2;

pub struct GpuEngines {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    /// Dedicated and shared memory in use per adapter; missing on Windows versions without the counter set.
    memory: Option<(PDH_HCOUNTER, PDH_HCOUNTER)>,
    buffer: Vec<u64>,
}

/// One reading of the counters.
#[derive(Debug, Default)]
pub struct GpuUse {
    /// For each process, its busiest engine type (3D, copy, video…), summed across that type's engines, as Task
    /// Manager does.
    pub by_pid: HashMap<u32, f32>,
    /// For each adapter (by LUID), how busy its busiest 3D engine is: the load a game puts on it.
    pub load_by_adapter: HashMap<u64, f32>,
    /// For each adapter (by LUID), its own memory and the system memory it shares, in use, in MB.
    pub memory_mb_by_adapter: HashMap<u64, (f32, f32)>,
}

impl GpuEngines {
    pub fn open() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            return None;
        }
        let path = wide(r"\GPU Engine(*)\Utilization Percentage");
        let mut counter = PDH_HCOUNTER::default();
        if unsafe { PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) } != 0 {
            unsafe { PdhCloseQuery(query) };
            return None;
        }
        let add = |path: &str| {
            let path = wide(path);
            let mut counter = PDH_HCOUNTER::default();
            (unsafe { PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) } == 0).then_some(counter)
        };
        let memory = add(r"\GPU Adapter Memory(*)\Dedicated Usage").zip(add(r"\GPU Adapter Memory(*)\Shared Usage"));
        // Rate counters need two collections before they have a value.
        unsafe { PdhCollectQueryData(query) };
        Some(Self { query, counter, memory, buffer: Vec::new() })
    }

    pub fn sample(&mut self) -> Option<GpuUse> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let engines = self.read(self.counter)?;

        // (pid, engine type) -> summed utilisation, and (adapter, 3D engine) -> summed utilisation.
        let mut per_process: HashMap<(u32, &str), f64> = HashMap::new();
        let mut per_engine: HashMap<(u64, u32), f64> = HashMap::new();
        for (name, value) in &engines {
            let Some(instance) = parse_instance(name) else { continue };
            *per_process.entry((instance.pid, instance.engine_type)).or_default() += value;
            if instance.engine_type == "3D" {
                *per_engine.entry((instance.luid, instance.engine)).or_default() += value;
            }
        }
        let mut out = GpuUse::default();
        for ((pid, _), v) in per_process {
            let e = out.by_pid.entry(pid).or_default();
            *e = e.max(v.min(100.0) as f32);
        }
        for ((luid, _), v) in per_engine {
            let e = out.load_by_adapter.entry(luid).or_default();
            *e = e.max(v.min(100.0) as f32);
        }

        if let Some((dedicated, shared)) = self.memory {
            for (counter, is_shared) in [(dedicated, false), (shared, true)] {
                for (name, bytes) in self.read(counter).unwrap_or_default() {
                    let Some(luid) = parse_luid(&name) else { continue };
                    let used = out.memory_mb_by_adapter.entry(luid).or_default();
                    let mb = (bytes / (1024.0 * 1024.0)) as f32;
                    if is_shared { used.1 += mb } else { used.0 += mb }
                }
            }
        }
        Some(out)
    }

    /// Every instance of a counter with a value above zero, as (instance name, value).
    fn read(&mut self, counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
        let (mut bytes, mut count) = (0u32, 0u32);
        let status = unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None) };
        if status != PDH_MORE_DATA || bytes == 0 {
            return Some(Vec::new());
        }
        self.buffer.resize((bytes as usize).div_ceil(8), 0);
        let items = self.buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(items)) } != 0 {
            return None;
        }
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count as usize {
            // SAFETY: PDH wrote `count` items into the buffer; names point into the same buffer.
            let item = unsafe { &*items.add(i) };
            if item.FmtValue.CStatus != 0 {
                continue;
            }
            let value = unsafe { item.FmtValue.Anonymous.doubleValue };
            if !(value.is_finite() && value > 0.0) {
                continue;
            }
            out.push((unsafe { item.szName.to_string() }.unwrap_or_default(), value));
        }
        Some(out)
    }
}

impl Drop for GpuEngines {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[derive(Debug, PartialEq)]
struct Instance<'a> {
    pid: u32,
    luid: u64,
    engine: u32,
    engine_type: &'a str,
}

/// "pid_9880_luid_0x00000000_0x00015b25_phys_0_eng_0_engtype_3D" -> process 9880, adapter 0x15b25, engine 0, "3D".
fn parse_instance(name: &str) -> Option<Instance<'_>> {
    let rest = name.strip_prefix("pid_")?;
    let pid = rest.split('_').next()?.parse().ok()?;
    let (before_type, engine_type) = name.rsplit_once("_engtype_")?;
    let engine = before_type.rsplit_once("_eng_")?.1.parse().ok()?;
    Some(Instance { pid, luid: parse_luid(name)?, engine, engine_type })
}

/// The adapter in an instance name: "..luid_0x00000001_0x00015b25_phys_0.." -> 0x1_0001_5b25.
fn parse_luid(name: &str) -> Option<u64> {
    let mut parts = name.split_once("luid_")?.1.split('_');
    let hex = |part: Option<&str>| u32::from_str_radix(part?.strip_prefix("0x")?, 16).ok();
    let (high, low) = (hex(parts.next())?, hex(parts.next())?);
    Some((u64::from(high) << 32) | u64::from(low))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_instance_names() {
        assert_eq!(
            parse_instance("pid_9880_luid_0x00000000_0x00015b25_phys_0_eng_6_engtype_VideoEncode"),
            Some(Instance { pid: 9880, luid: 0x15b25, engine: 6, engine_type: "VideoEncode" })
        );
        assert_eq!(parse_instance("_Total"), None);
        assert_eq!(parse_luid("luid_0x00000001_0x00015b25_phys_0"), Some(0x1_0001_5b25));
        assert_eq!(parse_luid("phys_0"), None);
    }

    #[test]
    fn reads_the_counters() {
        let mut g = GpuEngines::open().expect("GPU Engine counters");
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(g.sample().is_some());
    }
}
