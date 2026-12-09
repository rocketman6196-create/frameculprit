//! The raw SMBIOS table, which describes the memory modules among other things. Readable without admin.

use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};

pub fn smbios() -> Vec<u8> {
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, None) };
    if size == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u8; size as usize];
    let read = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut buf)) };
    buf.truncate(read.min(size) as usize);
    buf
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_memory_modules() {
        let modules = frameculprit_core::setup::smbios_memory(&super::smbios());
        eprintln!("{modules:#?}");
        assert!(!modules.is_empty());
        assert!(modules.iter().all(|m| m.size_mb >= 1024 && m.configured_mts.is_some()));
    }
}
