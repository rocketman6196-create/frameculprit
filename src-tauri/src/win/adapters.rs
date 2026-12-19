//! The graphics adapters Windows knows about, from DXGI: name, vendor and memory. Needs no admin and no driver,
//! so it lists integrated graphics the sensor helper can't see.

use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};

use frameculprit_core::snapshot::OsGpu;

const MB: f32 = 1024.0 * 1024.0;

/// Real GPUs only: software renderers and virtual display adapters are left out. Usage is filled in by the caller.
pub fn list() -> Vec<OsGpu> {
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return Vec::new() };
    let mut out: Vec<OsGpu> = Vec::new();
    for i in 0.. {
        // Fails with DXGI_ERROR_NOT_FOUND after the last adapter.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(i) }) else { break };
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else { continue };
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let Some(vendor) = vendor(desc.VendorId) else { continue };
        let luid = ((desc.AdapterLuid.HighPart as u32 as u64) << 32) | u64::from(desc.AdapterLuid.LowPart);
        if out.iter().any(|g| g.luid == luid) {
            continue;
        }
        let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
        out.push(OsGpu {
            luid,
            name: String::from_utf16_lossy(&desc.Description[..end]).trim().to_owned(),
            vendor: vendor.into(),
            dedicated_total_mb: desc.DedicatedVideoMemory as f32 / MB,
            shared_total_mb: desc.SharedSystemMemory as f32 / MB,
            ..Default::default()
        });
    }
    out
}

/// PCI vendor IDs, named as the sensor helper names them.
fn vendor(id: u32) -> Option<&'static str> {
    match id {
        0x10DE => Some("nvidia"),
        0x1002 | 0x1022 => Some("amd"),
        0x8086 => Some("intel"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_this_pcs_gpus() {
        let gpus = list();
        // The counters name adapters by the same id, which is what ties a load to a GPU.
        let mut engines = crate::win::gpu_engine::GpuEngines::open().expect("GPU Engine counters");
        std::thread::sleep(std::time::Duration::from_millis(500));
        let gpu_use = engines.sample().expect("a reading");
        for g in &gpus {
            println!(
                "{:#x} {} ({}) {:.0} + {:.0} MB, load {:?}, memory in use {:?}",
                g.luid,
                g.name,
                g.vendor,
                g.dedicated_total_mb,
                g.shared_total_mb,
                gpu_use.load_by_adapter.get(&g.luid),
                gpu_use.memory_mb_by_adapter.get(&g.luid)
            );
            assert!(!g.name.is_empty());
        }
        let known = |luid: &u64| gpus.iter().any(|g| g.luid == *luid);
        assert!(
            gpus.is_empty() || gpu_use.memory_mb_by_adapter.keys().any(known),
            "the counters and DXGI agree on adapter ids"
        );
    }

    #[test]
    fn names_the_vendors() {
        assert_eq!(vendor(0x10DE), Some("nvidia"));
        assert_eq!(vendor(0x8086), Some("intel"));
        assert_eq!(vendor(0x1414), None, "Microsoft Basic Render Driver");
    }
}
