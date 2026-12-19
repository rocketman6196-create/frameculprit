//! Details of a background app's process: its executable path, command line and description.
//!
//! These open the process with `PROCESS_QUERY_LIMITED_INFORMATION`, the least access Windows has. Callers must
//! never use them on the game or its anti-cheat; the collector only asks about apps listed in the table.

use std::ffi::c_void;

use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{PCWSTR, PWSTR};

use super::wide;

const PROCESS_COMMAND_LINE_INFORMATION: PROCESSINFOCLASS = PROCESSINFOCLASS(60);

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Opens the process only if it's still the one created at `create_time` (PIDs get reused).
fn open(pid: u32, create_time: i64) -> Option<Handle> {
    let h = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let (mut created, mut exited, mut kernel, mut user) = Default::default();
    unsafe { GetProcessTimes(h.0, &mut created, &mut exited, &mut kernel, &mut user) }.ok()?;
    (filetime(created) == create_time).then_some(h)
}

fn filetime(f: FILETIME) -> i64 {
    ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64
}

pub fn image_path(pid: u32, create_time: i64) -> Option<String> {
    let h = open(pid, create_time)?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// The full command line the process was started with (Windows 8.1 and later).
pub fn command_line(pid: u32, create_time: i64) -> Option<String> {
    let h = open(pid, create_time)?;
    let mut buf = vec![0u64; 4096];
    let mut needed = 0u32;
    let bytes = (buf.len() * 8) as u32;
    let status = unsafe {
        NtQueryInformationProcess(
            h.0,
            PROCESS_COMMAND_LINE_INFORMATION,
            buf.as_mut_ptr() as *mut c_void,
            bytes,
            &mut needed,
        )
    };
    if status.0 < 0 {
        return None;
    }
    // The buffer starts with a UNICODE_STRING pointing into the same buffer.
    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *const u16,
    }
    let us = unsafe { &*(buf.as_ptr() as *const UnicodeString) };
    if us.buffer.is_null() {
        return None;
    }
    let chars = unsafe { std::slice::from_raw_parts(us.buffer, us.length as usize / 2) };
    Some(String::from_utf16_lossy(chars))
}

/// The "File description" from the executable's version resource, e.g. "Google Chrome".
pub fn file_description(path: &str) -> Option<String> {
    let wpath = wide(path);
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(wpath.as_ptr()), None) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    unsafe { GetFileVersionInfoW(PCWSTR(wpath.as_ptr()), None, size, data.as_mut_ptr() as *mut c_void) }.ok()?;

    let query = |sub: &str| -> Option<(*const c_void, u32)> {
        let sub = wide(sub);
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        unsafe { VerQueryValueW(data.as_ptr() as *const c_void, PCWSTR(sub.as_ptr()), &mut ptr, &mut len) }
            .as_bool()
            .then_some((ptr as *const c_void, len))
    };
    // Use the first language the file declares; fall back to US English, Unicode.
    let (lang, cp) = query(r"\VarFileInfo\Translation")
        .filter(|(_, len)| *len >= 4)
        .map(|(p, _)| unsafe { (*(p as *const u16), *(p as *const u16).add(1)) })
        .unwrap_or((0x0409, 0x04B0));
    let (p, len) = query(&format!(r"\StringFileInfo\{lang:04x}{cp:04x}\FileDescription"))?;
    let chars = unsafe { std::slice::from_raw_parts(p as *const u16, len as usize) };
    let s = String::from_utf16_lossy(chars).trim_end_matches('\0').trim().to_owned();
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> (u32, i64) {
        let mut nt = super::super::ntquery::NtQuery::new();
        let p = nt.processes().unwrap().into_iter().find(|p| p.pid == std::process::id()).unwrap();
        (p.pid, p.create_time)
    }

    #[test]
    fn reads_own_path_and_command_line() {
        let (pid, created) = me();
        let path = image_path(pid, created).unwrap();
        assert!(path.to_ascii_lowercase().ends_with(".exe"), "{path}");
        assert!(command_line(pid, created).unwrap().contains("frameculprit"));
        assert_eq!(image_path(pid, created + 1), None, "a different creation time is a different process");
    }

    #[test]
    fn reads_a_system_file_description() {
        let windir = std::env::var("WINDIR").unwrap();
        assert_eq!(file_description(&format!(r"{windir}\notepad.exe")).as_deref(), Some("Notepad"));
    }
}
