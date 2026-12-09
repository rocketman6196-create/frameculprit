//! The game's main window, for capturing clips. Found by enumerating top-level windows and comparing their owning
//! process ID; the game's process is never opened.

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
};
use windows::core::BOOL;

struct Search {
    pid: u32,
    best: Option<(HWND, i64)>,
}

unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let s = unsafe { &mut *(lparam.0 as *mut Search) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid != s.pid || !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { IsIconic(hwnd) }.as_bool() {
        return true.into();
    }
    // Owned windows are dialogs and popups, not the game's main window.
    if unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok_and(|o| !o.is_invalid()) {
        return true.into();
    }
    let mut r = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut r) }.is_ok() {
        let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
        if area > 0 && s.best.is_none_or(|(_, a)| area > a) {
            s.best = Some((hwnd, area));
        }
    }
    true.into()
}

/// The largest visible, unowned top-level window of the process.
pub fn main_window(pid: u32) -> Option<HWND> {
    let mut s = Search { pid, best: None };
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut s as *mut Search as isize)) };
    s.best.map(|(h, _)| h)
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_window_for_a_process_without_one() {
        assert!(super::main_window(u32::MAX - 11).is_none());
    }
}
