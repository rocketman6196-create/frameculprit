//! Notices Windows signing out, restarting or shutting down. Tauri's exit event doesn't run then (the process is
//! ended), so whatever must happen before that (tuning back to stock, the "tuning was applied" marker removed so
//! a normal restart doesn't look like a crash) is done here. A hidden top-level window is needed: only those get
//! `WM_ENDSESSION`.

use std::sync::OnceLock;
use std::thread;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW, WINDOW_EX_STYLE,
    WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW, WS_OVERLAPPED,
};
use windows::core::w;

type Callback = Box<dyn Fn() + Send + Sync>;
static ON_END: OnceLock<Callback> = OnceLock::new();

/// Runs `on_end` once when Windows ends the session. Call once.
pub fn watch(on_end: impl Fn() + Send + Sync + 'static) {
    if ON_END.set(Box::new(on_end)).is_err() {
        return;
    }
    let _ = thread::Builder::new().name("session-end".into()).spawn(|| unsafe {
        let Ok(instance) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            lpszClassName: w!("FrameCulpritSessionEnd"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        // Never shown: WS_OVERLAPPED without WS_VISIBLE.
        let Ok(_hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("FrameCulpritSessionEnd"),
            w!("FrameCulprit"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        ) else {
            return;
        };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    });
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        // Never stand in the way of a shutdown.
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0
                && let Some(f) = ON_END.get()
            {
                f();
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
