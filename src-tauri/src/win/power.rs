//! Windows power plans: list them, read the active one, switch. Switching needs no admin.

use std::ffi::c_void;

use windows::Win32::Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree};
use windows::Win32::System::Power::{
    ACCESS_SCHEME, PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme,
};
use windows::core::GUID;

pub use frameculprit_core::model::PowerPlan;

pub fn guid_string(g: &GUID) -> String {
    format!("{g:?}").to_ascii_lowercase()
}

fn parse(s: &str) -> Option<GUID> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    (hex.len() == 32).then(|| u128::from_str_radix(&hex, 16).ok().map(GUID::from_u128)).flatten()
}

pub fn active() -> Option<String> {
    let mut ptr: *mut GUID = std::ptr::null_mut();
    if unsafe { PowerGetActiveScheme(None, &mut ptr) } != ERROR_SUCCESS || ptr.is_null() {
        return None;
    }
    let g = unsafe { *ptr };
    unsafe { LocalFree(Some(HLOCAL(ptr as *mut c_void))) };
    Some(guid_string(&g))
}

pub fn set_active(guid: &str) -> Result<(), String> {
    let g = parse(guid).ok_or("That power plan ID isn't valid.")?;
    match unsafe { PowerSetActiveScheme(None, Some(&g)) } {
        s if s == ERROR_SUCCESS => Ok(()),
        s => Err(format!("Windows didn't switch the power plan (error {}).", s.0)),
    }
}

pub fn list() -> Vec<PowerPlan> {
    let active = active();
    let mut out = Vec::new();
    for index in 0..64 {
        let mut g = GUID::zeroed();
        let mut size = std::mem::size_of::<GUID>() as u32;
        let status = unsafe {
            PowerEnumerate(None, None, None, ACCESS_SCHEME, index, Some(&mut g as *mut GUID as *mut u8), &mut size)
        };
        if status != ERROR_SUCCESS {
            break;
        }
        let guid = guid_string(&g);
        out.push(PowerPlan {
            name: friendly_name(&g).unwrap_or_else(|| guid.clone()),
            active: active.as_deref() == Some(&guid),
            guid,
        });
    }
    out
}

fn friendly_name(g: &GUID) -> Option<String> {
    let mut size = 0u32;
    let _ = unsafe { PowerReadFriendlyName(None, Some(g), None, None, None, &mut size) };
    if size == 0 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let status =
        unsafe { PowerReadFriendlyName(None, Some(g), None, None, Some(buf.as_mut_ptr() as *mut u8), &mut size) };
    (status == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf).trim_end_matches('\0').to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_plans_with_one_active() {
        let plans = list();
        assert!(!plans.is_empty());
        assert_eq!(plans.iter().filter(|p| p.active).count(), 1, "{plans:?}");
        assert!(plans.iter().all(|p| parse(&p.guid).is_some()));
        // Setting the plan that's already active changes nothing but proves the call works without admin.
        let current = active().unwrap();
        assert_eq!(set_active(&current), Ok(()));
        assert_eq!(active().unwrap(), current);
    }
}
