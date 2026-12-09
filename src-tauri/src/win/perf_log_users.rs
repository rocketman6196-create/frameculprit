//! The "Performance Log Users" group lets a normal (non-admin) process start the ETW trace PresentMon needs.
//! Its well-known SID is the same on every Windows language, unlike its name.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{CloseHandle, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows::Win32::Security::{CheckTokenMembership, PSID};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{PCWSTR, w};

use super::wide;

const SID: &str = "S-1-5-32-559";

/// Whether the current sign-in session already has the group (membership only applies after signing in again).
pub fn is_member() -> bool {
    unsafe {
        let mut sid = PSID::default();
        let sid_str = wide(SID);
        if ConvertStringSidToSidW(PCWSTR(sid_str.as_ptr()), &mut sid).is_err() {
            return false;
        }
        let mut member = windows::core::BOOL(0);
        let ok = CheckTokenMembership(None, sid, &mut member).is_ok();
        let _ = LocalFree(Some(HLOCAL(sid.0 as *mut c_void)));
        ok && member.as_bool()
    }
}

/// Windows PowerShell in the system folder, when it's there.
fn powershell_path() -> Option<String> {
    let mut buf = [0u16; 260];
    let len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    let path = format!(r"{}\WindowsPowerShell\v1.0\powershell.exe", String::from_utf16_lossy(&buf[..len]));
    std::path::Path::new(&path).is_file().then_some(path)
}

/// Adds the current user to the group through one UAC prompt. Takes effect after signing out and back in.
pub fn request_membership() -> Result<(), String> {
    let user = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
        (Ok(domain), Ok(name)) => format!("{domain}\\{name}"),
        (_, Ok(name)) => name,
        _ => return Err("Couldn't tell which Windows account you're signed in with.".into()),
    };
    // Single quotes in a PowerShell literal are escaped by doubling them.
    let user = user.replace('\'', "''");
    let script = format!(
        "try {{ Add-LocalGroupMember -SID '{SID}' -Member '{user}' -ErrorAction Stop }} \
         catch [Microsoft.PowerShell.Commands.MemberExistsException] {{ }} \
         catch {{ exit 1 }}"
    );
    let params = wide(&format!("-NoProfile -NonInteractive -WindowStyle Hidden -Command \"{script}\""));
    // By its full path: this is started elevated, so it must be Windows' own PowerShell and not whichever
    // "powershell.exe" the search path finds first.
    let powershell = wide(&powershell_path().ok_or("Windows PowerShell wasn't found in the System32 folder.")?);

    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(powershell.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|_| "The permission prompt was declined.".to_owned())?;
        if info.hProcess.is_invalid() {
            return Ok(());
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        if code == 0 { Ok(()) } else { Err("Windows couldn't add you to Performance Log Users.".into()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_powershell_is_found_by_its_full_path() {
        let path = powershell_path().expect("Windows PowerShell is part of Windows");
        assert!(std::path::Path::new(&path).is_absolute());
        assert!(path.to_ascii_lowercase().ends_with(r"\system32\windowspowershell\v1.0\powershell.exe"), "{path}");
    }
}
