//! Single instance. A second FrameCulprit would fight the first over the WebView2 profile and start a second
//! sensor sidecar, so a second launch focuses the existing window and exits instead.

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow};
use windows::core::{PCWSTR, w};

use super::wide;

/// The mutex handle, held for the life of the process. Windows releases it when the process exits,
/// even on a crash.
static MUTEX: AtomicIsize = AtomicIsize::new(0);

/// Claims the instance mutex, waiting up to `wait` for a previous instance to exit (used after an
/// elevated relaunch, while the old copy is still shutting down). Returns `false` if another copy holds it.
pub fn acquire(wait: Duration) -> bool {
    let start = Instant::now();
    loop {
        // The lock kept the name it had while the app was called Hitchwise, so a copy from before the rename and
        // this one never run together: they share the settings, the history and the WebView2 profile.
        let handle = unsafe { CreateMutexW(None, true, w!("Local\\Hitchwise.SingleInstance")) };
        // An elevated instance's mutex can be "access denied" to us; that still means one is running.
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS || handle.is_err();
        match handle {
            Ok(h) if !already => {
                MUTEX.store(h.0 as isize, Ordering::SeqCst);
                return true;
            }
            Ok(h) => unsafe {
                let _ = CloseHandle(h);
            },
            Err(_) => {}
        }
        if start.elapsed() >= wait {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Whether some process holds the mutex with this name. Used to tell whether a copy under the app's former name
/// is still running.
pub fn is_held(name: &str) -> bool {
    let name = wide(name);
    unsafe {
        let handle = CreateMutexW(None, false, PCWSTR(name.as_ptr()));
        let held = GetLastError() == ERROR_ALREADY_EXISTS || handle.is_err();
        if let Ok(h) = handle {
            let _ = CloseHandle(h);
        }
        held
    }
}

/// Lets another copy start while this one is still running (used while handing over to an elevated copy).
pub fn release() {
    let raw = MUTEX.swap(0, Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = CloseHandle(HANDLE(raw as *mut c_void));
        }
    }
}

/// Brings the running instance's window to the front (best effort; Windows may refuse if it is elevated).
/// Matches Tauri's window class too: titles compare without case, so a title alone also finds, say, an Explorer
/// window open on a "FrameCulprit" folder.
pub fn focus_existing(title: &str) {
    let title = wide(title);
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("Tauri Window"), PCWSTR(title.as_ptr())) {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
}
