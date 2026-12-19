//! The foreground window: which process owns it and whether it fills its monitor.
//! Reads window geometry only; never touches the process.

use std::mem::size_of;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForegroundWindow {
    pub pid: u32,
    pub covers_monitor: bool,
    /// The monitor the window is on, in physical pixels: (left, top, right, bottom).
    pub monitor: (i32, i32, i32, i32),
}

pub fn foreground() -> Option<ForegroundWindow> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }

        let mut window = RECT::default();
        GetWindowRect(hwnd, &mut window).ok()?;
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let covers_monitor = GetMonitorInfoW(monitor, &mut info).as_bool() && covers(&window, &info.rcMonitor);

        let m = info.rcMonitor;
        Some(ForegroundWindow { pid, covers_monitor, monitor: (m.left, m.top, m.right, m.bottom) })
    }
}

/// Borderless windows often overhang their monitor by a few pixels, so "covers" means contains.
fn covers(window: &RECT, monitor: &RECT) -> bool {
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l: i32, t: i32, rr: i32, b: i32) -> RECT {
        RECT { left: l, top: t, right: rr, bottom: b }
    }

    #[test]
    fn fullscreen_and_overhanging_windows_cover_the_monitor() {
        let mon = r(0, 0, 2560, 1440);
        assert!(covers(&r(0, 0, 2560, 1440), &mon));
        assert!(covers(&r(-8, -8, 2568, 1448), &mon));
        assert!(!covers(&r(0, 0, 2560, 1400), &mon), "taskbar visible: a maximised window, not full screen");
    }
}
