//! The game's executable path and version, for "what changed since last time", without opening the game's
//! process: `NtQuerySystemInformation(SystemProcessIdInformation)` gives the image name of any PID with no handle
//! at all, and the version comes from the file on disk. Nothing here touches the game process.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, QueryDosDeviceW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::core::PCWSTR;

use super::wide;

const SYSTEM_PROCESS_ID_INFORMATION: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(88);

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *mut u16,
}

#[repr(C)]
struct ProcessIdInformation {
    process_id: usize,
    image_name: UnicodeString,
}

/// `C:\Games\...\game.exe` for a PID, or `None` if it exited or the path can't be mapped to a drive letter.
pub fn image_path(pid: u32) -> Option<String> {
    let mut name = vec![0u16; 1024];
    let mut info = ProcessIdInformation {
        process_id: pid as usize,
        image_name: UnicodeString { length: 0, maximum_length: (name.len() * 2) as u16, buffer: name.as_mut_ptr() },
    };
    let status = unsafe {
        NtQuerySystemInformation(
            SYSTEM_PROCESS_ID_INFORMATION,
            &mut info as *mut _ as *mut c_void,
            size_of::<ProcessIdInformation>() as u32,
            std::ptr::null_mut(),
        )
    };
    if status.0 < 0 {
        return None;
    }
    let nt_path = String::from_utf16_lossy(&name[..info.image_name.length as usize / 2]);
    dos_path(&nt_path)
}

/// `\Device\HarddiskVolume3\Games\x.exe` → `D:\Games\x.exe`.
fn dos_path(nt_path: &str) -> Option<String> {
    for letter in b'A'..=b'Z' {
        let drive = format!("{}:", letter as char);
        let mut target = [0u16; 512];
        let n = unsafe { QueryDosDeviceW(PCWSTR(wide(&drive).as_ptr()), Some(&mut target)) } as usize;
        if n == 0 {
            continue;
        }
        let device = String::from_utf16_lossy(&target[..target.iter().position(|&c| c == 0).unwrap_or(n)]);
        if let Some(rest) = nt_path.strip_prefix(&device).filter(|r| r.starts_with('\\')) {
            return Some(format!("{drive}{rest}"));
        }
    }
    None
}

/// "1.40.2.7" from the file's version resource.
pub fn file_version(path: &str) -> Option<String> {
    let wpath = wide(path);
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(wpath.as_ptr()), None) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    unsafe { GetFileVersionInfoW(PCWSTR(wpath.as_ptr()), None, size, data.as_mut_ptr() as *mut c_void) }.ok()?;
    let mut ptr = std::ptr::null_mut();
    let mut len = 0u32;
    let root = wide("\\");
    if !unsafe { VerQueryValueW(data.as_ptr() as *const c_void, PCWSTR(root.as_ptr()), &mut ptr, &mut len) }.as_bool()
        || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
    {
        return None;
    }
    let fixed = unsafe { &*(ptr as *const VS_FIXEDFILEINFO) };
    let (ms, ls) = (fixed.dwFileVersionMS, fixed.dwFileVersionLS);
    let v = [ms >> 16, ms & 0xFFFF, ls >> 16, ls & 0xFFFF];
    (v != [0; 4]).then(|| v.iter().map(u32::to_string).collect::<Vec<_>>().join("."))
}

/// The game's version, read as described above.
pub fn game_version(pid: u32) -> Option<String> {
    file_version(&image_path(pid)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_its_own_path_and_a_system_file_version() {
        let path = image_path(std::process::id()).unwrap();
        assert!(path.len() > 3 && path.as_bytes()[1] == b':', "{path}");
        assert!(path.to_ascii_lowercase().ends_with(".exe"), "{path}");
        let windir = std::env::var("WINDIR").unwrap();
        let v = file_version(&format!(r"{windir}\System32\cmd.exe")).unwrap();
        assert!(v.split('.').count() == 4 && v.split('.').all(|p| p.parse::<u32>().is_ok()), "{v}");
        assert_eq!(image_path(u32::MAX - 7), None);
    }
}
