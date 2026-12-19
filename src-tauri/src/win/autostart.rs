//! "Start with Windows": a value under the user's Run key. It needs no admin and launches FrameCulprit as the
//! user at sign-in. (Not an elevated scheduled task: the per-user install folder is writable by the user, so a
//! task that runs it elevated without a prompt would let any program the user runs gain admin.)

use std::ffi::c_void;

use frameculprit_core::startup::{VALUE_NAME, command_line};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_BINARY, REG_SZ, RRF_RT_REG_BINARY, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{PCWSTR, w};

use super::wide;

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Where Task Manager's Startup tab records "Disabled".
const STARTUP_APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");

/// Registers (or removes) the sign-in launch for this executable. `reenable` also clears a "Disabled" set in
/// Task Manager, for when the user turns the setting on in FrameCulprit.
pub fn set(enabled: bool, reenable: bool) -> Result<(), String> {
    set_named(VALUE_NAME, enabled, reenable)
}

/// Removes a sign-in launch registered under another name (the app's former name), with its Task Manager state.
pub fn remove(value_name: &str) {
    let name = wide(value_name);
    let name = PCWSTR(name.as_ptr());
    let _ = delete(RUN, name);
    let _ = delete(STARTUP_APPROVED, name);
}

/// Moves what Task Manager's Startup tab stored for the entry named `old` ("Disabled", mostly) to `new`, and
/// removes the old entry. The entry itself is written again by [`set`], pointing at this copy. Returns whether
/// there was an old entry.
pub fn rename_from(old: &str, new: &str) -> bool {
    let (old, new) = (wide(old), wide(new));
    let (old, new) = (PCWSTR(old.as_ptr()), PCWSTR(new.as_ptr()));
    // Task Manager's record is 12 bytes; leave room.
    let mut state = [0u8; 64];
    let mut size = state.len() as u32;
    let had_state = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            STARTUP_APPROVED,
            old,
            RRF_RT_REG_BINARY,
            None,
            Some(state.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    }
    .is_ok();
    if had_state {
        let _ = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                STARTUP_APPROVED,
                new,
                REG_BINARY.0,
                Some(state.as_ptr() as *const c_void),
                size,
            )
        };
    }
    let mut none = 0u32;
    let had_entry = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            old,
            windows::Win32::System::Registry::RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut none),
        )
    }
    .is_ok();
    let _ = delete(RUN, old);
    let _ = delete(STARTUP_APPROVED, old);
    had_state || had_entry
}

fn set_named(value_name: &str, enabled: bool, reenable: bool) -> Result<(), String> {
    let name = wide(value_name);
    let name = PCWSTR(name.as_ptr());
    if !enabled {
        return delete(RUN, name);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let cmd = wide(&command_line(&exe.to_string_lossy()));
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN,
            name,
            REG_SZ.0,
            Some(cmd.as_ptr() as *const c_void),
            (cmd.len() * 2) as u32,
        )
    };
    if status.is_err() {
        return Err(format!("Windows didn't save the startup entry ({}).", status.0));
    }
    if reenable {
        delete(STARTUP_APPROVED, name)?;
    }
    Ok(())
}

fn delete(key: PCWSTR, name: PCWSTR) -> Result<(), String> {
    let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) };
    if status.is_ok() || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(format!("Windows didn't remove the startup entry ({}).", status.0))
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};

    use super::*;

    fn read(key: PCWSTR, value_name: &str) -> Option<String> {
        let name = wide(value_name);
        let mut buf = [0u16; 1024];
        let mut size = std::mem::size_of_val(&buf) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key,
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut c_void),
                Some(&mut size),
            )
        };
        status.is_ok().then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
    }

    /// Uses its own value name, so a real "Start with Windows" entry is never touched.
    #[test]
    fn registers_and_removes_the_sign_in_launch() {
        const NAME: &str = "FrameCulprit.SmokeTest";
        set_named(NAME, true, true).unwrap();
        let exe = std::env::current_exe().unwrap();
        assert_eq!(read(RUN, NAME), Some(command_line(&exe.to_string_lossy())));
        set_named(NAME, false, false).unwrap();
        assert_eq!(read(RUN, NAME), None);
        set_named(NAME, false, false).expect("removing a missing entry is fine");
    }

    /// Own value names again: a real entry is never touched.
    #[test]
    fn an_entry_under_the_former_name_hands_its_task_manager_state_over() {
        const OLD: &str = "FrameCulprit.SmokeTest.Old";
        const NEW: &str = "FrameCulprit.SmokeTest.New";
        assert!(!rename_from(OLD, NEW), "nothing under the old name");

        set_named(OLD, true, false).unwrap();
        // What Task Manager writes for "Disabled": 3 and a timestamp.
        let disabled = [3u8, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        let old = wide(OLD);
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                STARTUP_APPROVED,
                PCWSTR(old.as_ptr()),
                REG_BINARY.0,
                Some(disabled.as_ptr() as *const c_void),
                12,
            )
        }
        .ok()
        .unwrap();

        assert!(rename_from(OLD, NEW));
        assert_eq!(read(RUN, OLD), None, "the old entry is gone");
        let new = wide(NEW);
        let mut state = [0u8; 12];
        let mut size = 12u32;
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                STARTUP_APPROVED,
                PCWSTR(new.as_ptr()),
                RRF_RT_REG_BINARY,
                None,
                Some(state.as_mut_ptr() as *mut c_void),
                Some(&mut size),
            )
        }
        .ok()
        .unwrap();
        assert_eq!(state, disabled, "still disabled under the new name");
        delete(STARTUP_APPROVED, PCWSTR(new.as_ptr())).unwrap();
        assert!(!rename_from(OLD, NEW), "it runs once");
    }
}
