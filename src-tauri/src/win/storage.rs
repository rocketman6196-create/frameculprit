//! Physical drives: model, connection, SSD or hard drive, temperature, and which drive letters live on them.
//!
//! Drives are opened with no access rights at all, which is enough for these read-only queries and needs no
//! admin. Temperature comes from Windows' own storage temperature query, the same one Settings → Disks uses.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BusTypeNvme, BusTypeSata, BusTypeUsb, CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetDiskFreeSpaceExW, GetLogicalDrives, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY,
    PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_ID,
    STORAGE_PROPERTY_QUERY, STORAGE_TEMPERATURE_DATA_DESCRIPTOR, StorageDeviceProperty,
    StorageDeviceSeekPenaltyProperty, StorageDeviceTemperatureProperty,
};
use windows::core::PCWSTR;

use super::wide;

/// Physical drives checked: \\.\PhysicalDrive0 to 31.
const MAX_DRIVES: u32 = 32;

#[derive(Debug, Clone, PartialEq)]
pub struct DriveInfo {
    pub number: u32,
    pub model: String,
    /// "NVMe", "SATA", "USB" or "Other".
    pub bus: &'static str,
    /// `Some(true)` for a hard drive, `Some(false)` for an SSD, `None` when the drive doesn't say.
    pub spinning: Option<bool>,
}

/// A drive's temperature and its own warning and critical limits, in °C.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveTemp {
    pub temp_c: f32,
    pub warning_c: Option<f32>,
    pub critical_c: Option<f32>,
}

/// A drive letter's place and size.
#[derive(Debug, Clone, PartialEq)]
pub struct Volume {
    pub letter: char,
    pub disk: u32,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Opens a device for queries only (no read or write access).
fn open(path: &str) -> Option<Handle> {
    let p = wide(path);
    unsafe {
        CreateFileW(
            PCWSTR(p.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .ok()
    .map(Handle)
}

fn ioctl(h: &Handle, code: u32, input: Option<&[u8]>, out: &mut [u64]) -> Option<u32> {
    let mut returned = 0u32;
    unsafe {
        DeviceIoControl(
            h.0,
            code,
            input.map(|i| i.as_ptr() as *const c_void),
            input.map_or(0, |i| i.len() as u32),
            Some(out.as_mut_ptr() as *mut c_void),
            (out.len() * 8) as u32,
            Some(&mut returned),
            None,
        )
    }
    .ok()
    .map(|_| returned)
}

fn query(h: &Handle, property: STORAGE_PROPERTY_ID, out: &mut [u64]) -> Option<u32> {
    let q = STORAGE_PROPERTY_QUERY { PropertyId: property, QueryType: PropertyStandardQuery, ..Default::default() };
    let bytes = unsafe { std::slice::from_raw_parts(&q as *const _ as *const u8, size_of::<STORAGE_PROPERTY_QUERY>()) };
    ioctl(h, IOCTL_STORAGE_QUERY_PROPERTY, Some(bytes), out)
}

/// The physical drives present, with what they are.
pub fn drives() -> Vec<DriveInfo> {
    let mut out = Vec::new();
    for n in 0..MAX_DRIVES {
        let Some(h) = open(&format!(r"\\.\PhysicalDrive{n}")) else { continue };
        let mut buf = vec![0u64; 128];
        let Some(len) = query(&h, StorageDeviceProperty, &mut buf) else { continue };
        let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, len as usize) };
        let d = unsafe { &*(buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR) };
        let text = |offset: u32| -> String {
            let o = offset as usize;
            if o == 0 || o >= bytes.len() {
                return String::new();
            }
            let end = bytes[o..].iter().position(|b| *b == 0).map_or(bytes.len(), |p| o + p);
            String::from_utf8_lossy(&bytes[o..end]).trim().to_owned()
        };
        let vendor = text(d.VendorIdOffset);
        let product = text(d.ProductIdOffset);
        let model = match (vendor.is_empty(), product.is_empty()) {
            (_, true) => format!("Disk {n}"),
            (true, false) => product,
            (false, false) if product.to_ascii_lowercase().starts_with(&vendor.to_ascii_lowercase()) => product,
            (false, false) => format!("{vendor} {product}"),
        };
        let bus = match d.BusType {
            b if b == BusTypeNvme => "NVMe",
            b if b == BusTypeSata => "SATA",
            b if b == BusTypeUsb => "USB",
            _ => "Other",
        };

        let mut sp = vec![0u64; 2];
        let spinning = query(&h, StorageDeviceSeekPenaltyProperty, &mut sp)
            .filter(|len| *len as usize >= size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>())
            .map(|_| unsafe { (*(sp.as_ptr() as *const DEVICE_SEEK_PENALTY_DESCRIPTOR)).IncursSeekPenalty });
        out.push(DriveInfo { number: n, model, bus, spinning });
    }
    out
}

/// The drive's temperature, or `None` if it doesn't report one this way.
pub fn temperature(number: u32) -> Option<DriveTemp> {
    let h = open(&format!(r"\\.\PhysicalDrive{number}"))?;
    let mut buf = vec![0u64; 16];
    let len = query(&h, StorageDeviceTemperatureProperty, &mut buf)?;
    if (len as usize) < size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() {
        return None;
    }
    let d = unsafe { &*(buf.as_ptr() as *const STORAGE_TEMPERATURE_DATA_DESCRIPTOR) };
    if d.InfoCount == 0 {
        return None;
    }
    // The first entry is the drive's composite temperature.
    let t = d.TemperatureInfo[0].Temperature;
    let limit = |v: i16| (v > 0 && v < 150).then_some(v as f32);
    (t > -40 && t < 150).then(|| DriveTemp {
        temp_c: t as f32,
        warning_c: limit(d.WarningTemperature),
        critical_c: limit(d.CriticalTemperature),
    })
}

/// Fixed drive letters, which physical drive each is on, and how full it is.
pub fn volumes() -> Vec<Volume> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let Some(h) = open(&format!(r"\\.\{letter}:")) else { continue };
        let mut buf = vec![0u64; 2];
        if ioctl(&h, IOCTL_STORAGE_GET_DEVICE_NUMBER, None, &mut buf).is_none() {
            continue;
        }
        let dn = unsafe { &*(buf.as_ptr() as *const STORAGE_DEVICE_NUMBER) };
        let root = wide(&format!("{letter}:\\"));
        let (mut free, mut total) = (0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&mut free), Some(&mut total), None) }.is_err() {
            continue;
        }
        out.push(Volume { letter, disk: dn.DeviceNumber, total_bytes: total, free_bytes: free });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_this_pcs_drives_without_admin() {
        let drives = drives();
        let volumes = volumes();
        for d in &drives {
            println!("{d:?} temp={:?}", temperature(d.number));
        }
        println!("{volumes:?}");
        assert!(!drives.is_empty(), "every PC has a system drive");
        let system = std::env::var("SystemDrive").unwrap().chars().next().unwrap();
        let c = volumes.iter().find(|v| v.letter == system).expect("the system drive letter");
        assert!(drives.iter().any(|d| d.number == c.disk));
        assert!(c.total_bytes > c.free_bytes);
    }
}
