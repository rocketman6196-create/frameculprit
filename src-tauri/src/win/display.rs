//! Active monitors: name, resolution, refresh rate, the fastest rate offered at that resolution, and which GPU
//! they're plugged into. Read-only display configuration queries; no admin needed.

use std::mem::size_of;

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_ADAPTER_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_OTHER,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, LUID};
use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsW};
use windows::core::PCWSTR;

use frameculprit_core::setup::{MonitorFacts, instance_from_adapter_path};

/// `DEVMODEW.dmDisplayFlags`: an interlaced mode, never worth suggesting.
const DM_INTERLACED: u32 = 2;

fn utf16(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_owned()
}

fn header<T>(kind: windows::Win32::Devices::Display::DISPLAYCONFIG_DEVICE_INFO_TYPE, adapter: LUID, id: u32) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: kind, size: size_of::<T>() as u32, adapterId: adapter, id }
}

fn active_paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    // The topology can change between the two calls; retry a couple of times.
    for _ in 0..3 {
        let (mut paths, mut modes) = (0u32, 0u32);
        if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) } != ERROR_SUCCESS {
            return Vec::new();
        }
        let mut path_buf = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode_buf = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        let status = unsafe {
            QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path_buf.as_mut_ptr(), &mut modes, mode_buf.as_mut_ptr(), None)
        };
        if status == ERROR_SUCCESS {
            path_buf.truncate(paths as usize);
            return path_buf;
        }
    }
    Vec::new()
}

/// The current mode and the fastest non-interlaced rate at the same resolution, for a GDI device ("\\.\DISPLAY1").
fn modes(gdi: &str) -> Option<(u32, u32, Option<u32>)> {
    let name = super::wide(gdi);
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    if !unsafe { EnumDisplaySettingsW(PCWSTR(name.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode) }.as_bool() {
        return None;
    }
    let (width, height) = (mode.dmPelsWidth, mode.dmPelsHeight);
    let mut max = None;
    for i in 0..4096 {
        let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        if !unsafe { EnumDisplaySettingsW(PCWSTR(name.as_ptr()), ENUM_DISPLAY_SETTINGS_MODE(i), &mut m) }.as_bool() {
            break;
        }
        let interlaced = unsafe { m.Anonymous2.dmDisplayFlags } & DM_INTERLACED != 0;
        if m.dmPelsWidth == width && m.dmPelsHeight == height && !interlaced && m.dmDisplayFrequency > 1 {
            max = max.max(Some(m.dmDisplayFrequency));
        }
    }
    Some((width, height, max))
}

/// Every active, physical monitor. Virtual displays (remote desktop and streaming apps) are left out.
pub fn monitors() -> Vec<MonitorFacts> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for path in active_paths() {
        let target = path.targetInfo;
        if seen.contains(&(target.adapterId.LowPart, target.adapterId.HighPart, target.id)) {
            continue;
        }
        seen.push((target.adapterId.LowPart, target.adapterId.HighPart, target.id));
        let tech = target.outputTechnology;
        if tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_OTHER {
            continue;
        }

        let mut name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: header::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, target.adapterId, target.id),
            ..Default::default()
        };
        let monitor = if unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } == 0 { utf16(&name.monitorFriendlyDeviceName) } else { String::new() };

        let source = path.sourceInfo;
        let mut gdi = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: header::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, source.adapterId, source.id),
            ..Default::default()
        };
        if unsafe { DisplayConfigGetDeviceInfo(&mut gdi.header) } != 0 {
            continue;
        }
        let Some((width, height, max_hz)) = modes(&utf16(&gdi.viewGdiDeviceName)) else { continue };

        let mut adapter = DISPLAYCONFIG_ADAPTER_NAME {
            header: header::<DISPLAYCONFIG_ADAPTER_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME, source.adapterId, 0),
            ..Default::default()
        };
        let adapter = (unsafe { DisplayConfigGetDeviceInfo(&mut adapter.header) } == 0)
            .then(|| instance_from_adapter_path(&utf16(&adapter.adapterDevicePath)))
            .flatten();
        // Only monitors on a real (PCI) graphics adapter; virtual display drivers sit under ROOT\.
        if adapter.as_deref().is_some_and(|a| !a.to_ascii_uppercase().starts_with(r"PCI\")) {
            continue;
        }

        let rate = target.refreshRate;
        let current_hz = if rate.Denominator > 0 { f64::from(rate.Numerator) / f64::from(rate.Denominator) } else { 0.0 };
        out.push(MonitorFacts {
            name: monitor,
            internal: tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
            width,
            height,
            current_hz,
            max_hz,
            adapter,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn lists_monitors() {
        let monitors = super::monitors();
        eprintln!("{monitors:#?}");
        for m in &monitors {
            assert!(m.width > 0 && m.height > 0, "{m:?}");
            assert!(m.current_hz > 20.0, "{m:?}");
            assert!(m.max_hz.is_some_and(|max| f64::from(max) + 1.0 >= m.current_hz), "{m:?}");
        }
    }
}
