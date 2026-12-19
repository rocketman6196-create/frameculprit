use std::ffi::c_void;

use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::core::PCWSTR;

use super::wide;

fn string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let subkey = wide(subkey);
    let value = wide(value);
    let mut buf = [0u16; 512];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return None;
    }
    let chars = (size as usize / 2).saturating_sub(1).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..chars]).trim().to_owned();
    (!s.is_empty()).then_some(s)
}

fn dword(root: HKEY, subkey: &str, value: &str) -> Option<u32> {
    let subkey = wide(subkey);
    let value = wide(value);
    let mut out = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut out as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(out)
}

pub fn hklm_string(subkey: &str, value: &str) -> Option<String> {
    string(HKEY_LOCAL_MACHINE, subkey, value)
}

pub fn hkcu_string(subkey: &str, value: &str) -> Option<String> {
    string(HKEY_CURRENT_USER, subkey, value)
}

pub fn hklm_dword(subkey: &str, value: &str) -> Option<u32> {
    dword(HKEY_LOCAL_MACHINE, subkey, value)
}

pub fn hkcu_dword(subkey: &str, value: &str) -> Option<u32> {
    dword(HKEY_CURRENT_USER, subkey, value)
}

/// e.g. "Intel(R) Core(TM) i5-14400". Available without admin or the sensor sidecar.
pub fn cpu_name() -> Option<String> {
    hklm_string(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
}

/// PawnIO's installer registers itself here; LibreHardwareMonitor checks the same key.
pub fn pawn_io_version() -> Option<String> {
    hklm_string(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO", "DisplayVersion")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_strings_and_dwords() {
        assert!(hklm_string(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "ProductName").is_some());
        assert!(
            hklm_dword(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentMajorVersionNumber")
                .is_some_and(|v| v >= 10)
        );
        assert_eq!(hkcu_dword(r"Software\FrameCulprit-does-not-exist", "x"), None);
        // A string value read as a DWORD is refused, not misread.
        assert_eq!(hklm_dword(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "ProductName"), None);
    }
}
