//! The dashboard sleeps while it's minimised or hidden: its WebView is hidden and suspended (like a sleeping
//! browser tab), asked to use less memory, and sent no events. A game usually runs with the dashboard minimised,
//! so this is where most of FrameCulprit's footprint during play is saved. Restoring the window wakes it before
//! it's drawn and hands it the latest snapshot at once.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, ICoreWebView2_3,
    ICoreWebView2_19,
};
use webview2_com::TrySuspendCompletedHandler;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
use windows::core::Interface;

use crate::{AppState, collector};

pub const LABEL: &str = "main";

static ASLEEP: AtomicBool = AtomicBool::new(false);

/// Whether the dashboard should get events. The collector skips it while it sleeps.
pub fn awake() -> bool {
    !ASLEEP.load(Ordering::Relaxed)
}

/// Called on the dashboard's window events (on the main thread): puts the WebView to sleep when the window is
/// minimised or hidden, and wakes it when it's back.
pub fn sync(window: &WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else { return };
    let hidden = unsafe { IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() };
    if ASLEEP.swap(hidden, Ordering::Relaxed) == hidden {
        return;
    }
    let _ = window.with_webview(move |webview| unsafe {
        let controller = webview.controller();
        let _ = controller.SetIsVisible(!hidden);
        let Ok(core) = controller.CoreWebView2() else { return };
        if let Ok(core) = core.cast::<ICoreWebView2_19>() {
            let level = if hidden {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            let _ = core.SetMemoryUsageTargetLevel(level);
        }
        if let Ok(core) = core.cast::<ICoreWebView2_3>() {
            // Suspending needs the WebView hidden first (done above). Showing it resumes it; Resume is a no-op then.
            let _ = if hidden {
                core.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))))
            } else {
                core.Resume()
            };
        }
    });
    if !hidden {
        catch_up(window.app_handle());
    }
}

/// Sends the newest snapshot straight away, so a restored dashboard never shows numbers from before it slept.
fn catch_up(app: &AppHandle) {
    let Some(state) = app.try_state::<std::sync::Arc<AppState>>() else { return };
    if let Some(snapshot) = collector::latest(&state) {
        let _ = app.emit_to(LABEL, collector::TELEMETRY_EVENT, &snapshot);
    }
}
