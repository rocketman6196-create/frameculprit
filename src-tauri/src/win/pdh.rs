//! Performance counters (PDH) for effective CPU clock and paging.

use std::collections::HashMap;

use frameculprit_core::drives::{DiskRates, disk_number};
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW,
    PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::core::PCWSTR;

use super::wide;

#[derive(Debug, Clone, Copy, Default)]
pub struct PdhSample {
    pub performance_pct: Option<f64>,
    pub base_mhz: Option<f64>,
    pub pages_input_per_sec: Option<f64>,
}

pub struct Pdh {
    query: PDH_HQUERY,
    performance: Option<PDH_HCOUNTER>,
    frequency: Option<PDH_HCOUNTER>,
    pages_input: Option<PDH_HCOUNTER>,
}

impl Pdh {
    pub fn open() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            return None;
        }
        let pdh = Self {
            query,
            // English names work on every Windows display language.
            performance: add(query, r"\Processor Information(_Total)\% Processor Performance"),
            frequency: add(query, r"\Processor Information(_Total)\Processor Frequency"),
            pages_input: add(query, r"\Memory\Pages Input/sec"),
        };
        // Rate counters need two collections before they have a value.
        unsafe { PdhCollectQueryData(query) };
        Some(pdh)
    }

    pub fn sample(&self) -> PdhSample {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return PdhSample::default();
        }
        PdhSample {
            performance_pct: self.performance.and_then(read),
            base_mhz: self.frequency.and_then(read),
            pages_input_per_sec: self.pages_input.and_then(read),
        }
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// Total disk throughput, on its own query so the 4 Hz activity sampler can collect it independently.
pub struct DiskCounter {
    query: PDH_HQUERY,
    bytes: Option<PDH_HCOUNTER>,
}

impl DiskCounter {
    pub fn open() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            return None;
        }
        let bytes = add(query, r"\PhysicalDisk(_Total)\Disk Bytes/sec");
        unsafe { PdhCollectQueryData(query) };
        Some(Self { query, bytes })
    }

    /// Bytes per second read and written since the previous call.
    pub fn bytes_per_sec(&self) -> Option<f64> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        self.bytes.and_then(read)
    }
}

impl Drop for DiskCounter {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// Read and write speed and busy time of every physical drive, for the Drives card.
pub struct PhysicalDisks {
    query: PDH_HQUERY,
    read: Option<PDH_HCOUNTER>,
    write: Option<PDH_HCOUNTER>,
    idle: Option<PDH_HCOUNTER>,
    buffer: Vec<u64>,
}

impl PhysicalDisks {
    pub fn open() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            return None;
        }
        let disks = Self {
            query,
            read: add(query, r"\PhysicalDisk(*)\Disk Read Bytes/sec"),
            write: add(query, r"\PhysicalDisk(*)\Disk Write Bytes/sec"),
            idle: add(query, r"\PhysicalDisk(*)\% Idle Time"),
            buffer: Vec::new(),
        };
        unsafe { PdhCollectQueryData(query) };
        Some(disks)
    }

    /// Rates per disk number since the previous call.
    pub fn sample(&mut self) -> Option<HashMap<u32, DiskRates>> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let mut out: HashMap<u32, DiskRates> = HashMap::new();
        for (counter, field) in [(self.read, 0), (self.write, 1), (self.idle, 2)] {
            let Some(counter) = counter else { continue };
            for (name, v) in read_array(counter, &mut self.buffer) {
                let Some(n) = disk_number(&name) else { continue };
                let r = out.entry(n).or_default();
                match field {
                    0 => r.read_bps = v,
                    1 => r.write_bps = v,
                    _ => r.busy_pct = 100.0 - v.clamp(0.0, 100.0),
                }
            }
        }
        Some(out)
    }
}

impl Drop for PhysicalDisks {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

const PDH_MORE_DATA: u32 = 0x8000_07D2;

/// Every instance of a wildcard counter as (instance name, value).
fn read_array(counter: PDH_HCOUNTER, buffer: &mut Vec<u64>) -> Vec<(String, f64)> {
    let (mut bytes, mut count) = (0u32, 0u32);
    if unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None) } != PDH_MORE_DATA {
        return Vec::new();
    }
    buffer.resize((bytes as usize).div_ceil(8), 0);
    let items = buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    if unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(items)) } != 0 {
        return Vec::new();
    }
    (0..count as usize)
        .filter_map(|i| {
            // SAFETY: PDH wrote `count` items; their names point into the same buffer.
            let item = unsafe { &*items.add(i) };
            if item.FmtValue.CStatus != 0 {
                return None;
            }
            let v = unsafe { item.FmtValue.Anonymous.doubleValue };
            let name = unsafe { item.szName.to_string() }.ok()?;
            v.is_finite().then_some((name, v))
        })
        .collect()
}

fn add(query: PDH_HQUERY, path: &str) -> Option<PDH_HCOUNTER> {
    let path = wide(path);
    let mut counter = PDH_HCOUNTER::default();
    let status = unsafe { PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) };
    (status == 0).then_some(counter)
}

fn read(counter: PDH_HCOUNTER) -> Option<f64> {
    let mut value = PDH_FMT_COUNTERVALUE::default();
    let status = unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut value) };
    if status != 0 || value.CStatus != 0 {
        return None;
    }
    let v = unsafe { value.Anonymous.doubleValue };
    v.is_finite().then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_physical_disk() {
        let mut d = PhysicalDisks::open().expect("PhysicalDisk counters");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let rates = d.sample().unwrap();
        println!("{rates:?}");
        assert!(!rates.is_empty());
        assert!(rates.values().all(|r| (0.0..=100.0).contains(&r.busy_pct)));
    }
}
