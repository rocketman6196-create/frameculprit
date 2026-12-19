//! Graphics adapters from the device tree: name, PCIe link width and driver. Configuration Manager reads these
//! properties without admin and without opening the GPU.

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GETIDLIST_FILTER_CLASS, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW, CM_Get_Device_ID_List_SizeW,
    CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_DriverDate, DEVPKEY_Device_DriverVersion, DEVPROP_TYPE_BYTE,
    DEVPROP_TYPE_FILETIME, DEVPROP_TYPE_STRING, DEVPROP_TYPE_UINT16, DEVPROP_TYPE_UINT32, DEVPROPTYPE,
};
use windows::Win32::Foundation::DEVPROPKEY;
use windows::core::{GUID, PCWSTR};

use frameculprit_core::setup::{GpuFacts, vendor_from_instance};

/// The "Display adapters" device class.
const DISPLAY_CLASS: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";

// pciprop.h; the windows crate only exposes these under its WiFi module.
const PCI: GUID = GUID::from_u128(0x3ab22e31_8264_4b4e_9af5_a8d2d8e33e62);
const CURRENT_LINK_WIDTH: DEVPROPKEY = DEVPROPKEY { fmtid: PCI, pid: 10 };
const MAX_LINK_WIDTH: DEVPROPKEY = DEVPROPKEY { fmtid: PCI, pid: 12 };

/// FILETIME ticks (100 ns since 1601) at the Unix epoch.
const UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

fn property(devinst: u32, key: &DEVPROPKEY) -> Option<(DEVPROPTYPE, Vec<u8>)> {
    let mut kind = DEVPROPTYPE(0);
    let mut buf = vec![0u8; 512];
    let mut size = buf.len() as u32;
    let status = unsafe { CM_Get_DevNode_PropertyW(devinst, key, &mut kind, Some(buf.as_mut_ptr()), &mut size, 0) };
    if status != CR_SUCCESS {
        return None;
    }
    buf.truncate(size as usize);
    Some((kind, buf))
}

fn string(devinst: u32, key: &DEVPROPKEY) -> Option<String> {
    let (kind, buf) = property(devinst, key)?;
    if kind != DEVPROP_TYPE_STRING {
        return None;
    }
    let wide: Vec<u16> =
        buf.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    let s = String::from_utf16_lossy(&wide).trim().to_owned();
    (!s.is_empty()).then_some(s)
}

fn number(devinst: u32, key: &DEVPROPKEY) -> Option<u32> {
    let (kind, b) = property(devinst, key)?;
    match kind {
        k if k == DEVPROP_TYPE_UINT32 && b.len() >= 4 => Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        k if k == DEVPROP_TYPE_UINT16 && b.len() >= 2 => Some(u32::from(u16::from_le_bytes([b[0], b[1]]))),
        k if k == DEVPROP_TYPE_BYTE && !b.is_empty() => Some(u32::from(b[0])),
        _ => None,
    }
}

fn unix_ms(devinst: u32, key: &DEVPROPKEY) -> Option<f64> {
    let (kind, b) = property(devinst, key)?;
    if kind != DEVPROP_TYPE_FILETIME || b.len() < 8 {
        return None;
    }
    let ticks = u64::from_le_bytes(b[..8].try_into().ok()?);
    (ticks > UNIX_EPOCH_TICKS).then(|| (ticks - UNIX_EPOCH_TICKS) as f64 / 10_000.0)
}

/// Instance IDs of the present display adapters.
fn display_adapters() -> Vec<String> {
    let filter = super::wide(DISPLAY_CLASS);
    let flags = CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT;
    let mut len = 0u32;
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut len, PCWSTR(filter.as_ptr()), flags) } != CR_SUCCESS || len == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u16; len as usize];
    if unsafe { CM_Get_Device_ID_ListW(PCWSTR(filter.as_ptr()), &mut buf, flags) } != CR_SUCCESS {
        return Vec::new();
    }
    buf.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

/// Every PCI graphics adapter. Virtual display drivers (ROOT\…) and Microsoft's basic display driver are left out.
pub fn gpus() -> Vec<GpuFacts> {
    let mut out = Vec::new();
    for id in display_adapters() {
        if !id.to_ascii_uppercase().starts_with(r"PCI\") {
            continue;
        }
        let wide = super::wide(&id);
        let mut devinst = 0u32;
        if unsafe { CM_Locate_DevNodeW(&mut devinst, PCWSTR(wide.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
            continue;
        }
        let vendor_id = vendor_from_instance(&id);
        if vendor_id == Some(0x1414) {
            continue;
        }
        out.push(GpuFacts {
            name: string(devinst, &DEVPKEY_Device_DeviceDesc).unwrap_or_else(|| "Graphics adapter".into()),
            vendor_id,
            link_width: number(devinst, &CURRENT_LINK_WIDTH),
            max_link_width: number(devinst, &MAX_LINK_WIDTH),
            driver_version: string(devinst, &DEVPKEY_Device_DriverVersion),
            driver_date_ms: unix_ms(devinst, &DEVPKEY_Device_DriverDate),
            instance_id: id,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn lists_gpus() {
        let gpus = super::gpus();
        eprintln!("{gpus:#?}");
        assert!(!gpus.is_empty());
        for g in &gpus {
            assert!(g.vendor_id.is_some(), "{g:?}");
            assert!(g.driver_version.is_some(), "{g:?}");
            // 2000-01-01 or later.
            assert!(g.driver_date_ms.is_some_and(|d| d > 946_684_800_000.0), "{g:?}");
        }
    }
}
