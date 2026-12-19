//! Closing background apps the user picked.
//!
//! Graceful close goes through the Restart Manager, the API installers use: it sends the app the same messages
//! Windows sends at sign-out, so it can save and exit cleanly. Force close terminates the processes and is only
//! offered after a graceful close failed and the user confirmed again.

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, FILETIME};
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_UNIQUE_PROCESS, RmEndSession, RmRegisterResources, RmShutdown, RmStartSession,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
};
use windows::core::PWSTR;

/// Why an app didn't close, in plain English, and whether forcing it could work.
#[derive(Debug)]
pub struct Refusal {
    pub message: String,
    pub can_force: bool,
}

const ADMIN: &str = "Windows refused: it runs as administrator. Run FrameCulprit as admin to close it.";

fn refused(message: impl Into<String>, can_force: bool) -> Refusal {
    Refusal { message: message.into(), can_force }
}

/// Asks the processes to exit, and returns once they have or one refused.
pub fn graceful(targets: &[(u32, i64)]) -> Result<(), Refusal> {
    let mut session = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let status = unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) };
    if status != ERROR_SUCCESS {
        return Err(refused(format!("Windows couldn't start closing it (error {}).", status.0), true));
    }
    let procs: Vec<RM_UNIQUE_PROCESS> = targets
        .iter()
        .map(|&(pid, created)| RM_UNIQUE_PROCESS {
            dwProcessId: pid,
            ProcessStartTime: FILETIME { dwLowDateTime: created as u32, dwHighDateTime: (created >> 32) as u32 },
        })
        .collect();
    let result = (|| {
        let status = unsafe { RmRegisterResources(session, None, Some(&procs), None) };
        if status != ERROR_SUCCESS {
            return Err(refused(format!("Windows couldn't reach it (error {}).", status.0), true));
        }
        // Flags 0: graceful only. The call returns once the apps have exited or refused.
        match unsafe { RmShutdown(session, 0, None) } {
            s if s == ERROR_SUCCESS => Ok(()),
            s if s.0 == 5 => Err(refused(ADMIN, false)),
            s if s.0 == 351 => {
                Err(refused("It didn't close when asked (it may be showing a dialog or keeping itself open).", true))
            }
            s => Err(refused(format!("It didn't close (error {}).", s.0), true)),
        }
    })();
    let _ = unsafe { RmEndSession(session) };
    result
}

/// Terminates the processes. Unsaved work in them is lost.
pub fn force(targets: &[(u32, i64)]) -> Result<(), Refusal> {
    let mut denied = false;
    for &(pid, created) in targets {
        let Ok(h) = (unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
            // Gone already, or not ours to touch.
            denied |= still_running(pid, created);
            continue;
        };
        let (mut c, mut e, mut k, mut u) = Default::default();
        let same = unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) }.is_ok() && filetime(c) == created;
        if same && unsafe { TerminateProcess(h, 1) }.is_err() {
            denied = true;
        }
        let _ = unsafe { CloseHandle(h) };
    }
    if denied { Err(refused(ADMIN, false)) } else { Ok(()) }
}

fn filetime(f: FILETIME) -> i64 {
    ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64
}

fn still_running(pid: u32, created: i64) -> bool {
    let mut nt = super::ntquery::NtQuery::new();
    nt.processes().unwrap_or_default().iter().any(|p| p.pid == pid && p.create_time == created)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::{Duration, Instant};

    fn target(child: &std::process::Child) -> (u32, i64) {
        let pid = child.id();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let mut nt = super::super::ntquery::NtQuery::new();
            if let Some(p) = nt.processes().unwrap().into_iter().find(|p| p.pid == pid) {
                return (pid, p.create_time);
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn exited(child: &mut std::process::Child) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if child.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// A windowed app (a hidden WinForms form, like a tray app) exits when asked the sign-out way.
    #[test]
    fn graceful_close_reaches_a_hidden_window_app() {
        let script = "Add-Type -A System.Windows.Forms; $f = New-Object Windows.Forms.Form; \
                      $f.ShowInTaskbar = $false; $f.WindowState = 'Minimized'; [Windows.Forms.Application]::Run($f)";
        let mut child = Command::new("powershell").args(["-NoProfile", "-Command", script]).spawn().unwrap();
        let t = target(&child);
        std::thread::sleep(Duration::from_secs(3)); // let the form appear
        let r = graceful(&[t]);
        let gone = exited(&mut child);
        if !gone {
            let _ = child.kill();
        }
        assert!(r.is_ok() && gone, "{r:?}, exited: {gone}");
    }

    #[test]
    fn force_close_and_reused_pids() {
        let mut child = Command::new("powershell").args(["-NoProfile", "-Command", "Start-Sleep 30"]).spawn().unwrap();
        let (pid, created) = target(&child);
        // The wrong creation time means "a different process": left alone.
        assert!(force(&[(pid, created + 1)]).is_ok());
        assert!(child.try_wait().unwrap().is_none());
        assert!(force(&[(pid, created)]).is_ok());
        assert!(exited(&mut child));
    }
}
