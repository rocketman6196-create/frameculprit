//! Lowering a background app's CPU priority while a game runs, and putting it back afterwards. Only ever used on
//! apps the user listed in a profile; never on the game.

use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, GetPriorityClass, GetProcessTimes, OpenProcess, PROCESS_CREATION_FLAGS,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, SetPriorityClass,
};

const IDLE_PRIORITY_CLASS: u32 = 0x40;

/// Sets one process to the given priority class, if it's still the process created at `created`. Returns the
/// class it had before.
pub fn set(pid: u32, created: i64, class: u32) -> Option<u32> {
    change(pid, created, class, false)
}

fn change(pid: u32, created: i64, class: u32, only_lower: bool) -> Option<u32> {
    unsafe {
        let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut c, mut e, mut k, mut u) =
            (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let same = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).is_ok()
            && (((c.dwHighDateTime as i64) << 32) | c.dwLowDateTime as i64) == created;
        let before = GetPriorityClass(h);
        let already_low = only_lower && (before == IDLE_PRIORITY_CLASS || before == class);
        let ok = same && before != 0 && !already_low && SetPriorityClass(h, PROCESS_CREATION_FLAGS(class)).is_ok();
        let _ = CloseHandle(h);
        ok.then_some(before)
    }
}

/// Lowers to below normal, but never raises: an app already at idle or below normal is left alone (and `None`
/// is returned, since there's nothing to restore).
pub fn lower(pid: u32, created: i64) -> Option<u32> {
    change(pid, created, BELOW_NORMAL_PRIORITY_CLASS.0, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowers_and_restores_a_child_process() {
        let mut child = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "Start-Sleep 20"])
            .spawn()
            .unwrap();
        let pid = child.id();
        let created = loop {
            let mut nt = super::super::ntquery::NtQuery::new();
            if let Some(p) = nt.processes().unwrap().into_iter().find(|p| p.pid == pid) {
                break p.create_time;
            }
        };
        assert_eq!(lower(pid, created + 1), None, "a different creation time is a different process");
        let before = lower(pid, created).unwrap();
        assert_eq!(before, 0x20, "NORMAL_PRIORITY_CLASS");
        assert_eq!(lower(pid, created), None, "already lowered: nothing to restore twice");
        assert_eq!(set(pid, created, before), Some(BELOW_NORMAL_PRIORITY_CLASS.0));
        let _ = child.kill();
        let _ = child.wait();
    }
}
