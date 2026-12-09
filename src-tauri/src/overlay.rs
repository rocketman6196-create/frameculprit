//! The in-game overlay: a small, transparent, click-through window that stays on top of a borderless or windowed
//! game. It never takes focus and never touches the game; it's simply drawn above it. Exclusive fullscreen
//! leaves no room for any window on top, so the overlay hides there and the dashboard says why.
//!
//! The window exists only while a game is detected, so it costs nothing the rest of the time.

use std::mem::size_of;
use std::sync::Mutex;

use frameculprit_core::model::OverlayStatus;
use frameculprit_core::overlay::{WIDTH, place};
use frameculprit_core::settings::OverlaySettings;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromRect};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

pub const LABEL: &str = "overlay";
/// Height until the overlay page reports its own.
const INITIAL_HEIGHT: f64 = 220.0;

/// (left, top, right, bottom) in physical pixels.
type Rect = (i32, i32, i32, i32);

#[derive(Default)]
struct State {
    game: bool,
    /// The user switched to the full panel with the hotkey; the overlay waits until they switch back.
    panel_mode: bool,
    blocked: bool,
    visible: bool,
    monitor: Option<Rect>,
    settings: OverlaySettings,
    height: Option<f64>,
}

pub struct Overlay {
    app: AppHandle,
    state: Mutex<State>,
}

impl Overlay {
    pub fn new(app: AppHandle) -> Self {
        Self { app, state: Mutex::new(State::default()) }
    }

    /// Called once a second by the collector.
    pub fn update(&self, game: bool, game_monitor: Option<Rect>, blocked: bool, settings: &OverlaySettings) {
        let Ok(mut s) = self.state.lock() else { return };
        if !game {
            s.panel_mode = false;
        }
        let moved = game_monitor.is_some() && game_monitor != s.monitor || s.settings.corner != settings.corner;
        s.game = game;
        s.blocked = blocked;
        if game_monitor.is_some() {
            s.monitor = game_monitor;
        }
        s.settings = settings.clone();
        let want = settings.enabled && game && !blocked && !s.panel_mode;

        if !game {
            // Free the window (and its WebView memory) until the next game.
            s.visible = false;
            if let Some(w) = self.app.get_webview_window(LABEL) {
                let _ = w.destroy();
            }
            return;
        }
        if want && !s.visible {
            if let Some(w) = self.window() {
                self.position(&w, &s);
                show(&w, true);
                s.visible = true;
            }
        } else if !want && s.visible {
            if let Some(w) = self.app.get_webview_window(LABEL) {
                show(&w, false);
            }
            s.visible = false;
        } else if want && moved {
            if let Some(w) = self.app.get_webview_window(LABEL) {
                self.position(&w, &s);
            }
        }
    }

    /// The hotkey: with a game running, switch between the overlay and the full panel; otherwise show or
    /// minimise the panel.
    pub fn toggle(&self) {
        let Some(main) = self.app.get_webview_window("main") else { return };
        let Ok(mut s) = self.state.lock() else { return };
        let panel_up = main.is_visible().unwrap_or(false) && !main.is_minimized().unwrap_or(false);
        let to_panel = if s.game { !s.panel_mode || !panel_up } else { !panel_up };

        if to_panel {
            s.panel_mode = s.game;
            if let Some(w) = self.app.get_webview_window(LABEL) {
                show(&w, false);
            }
            s.visible = false;
            let _ = main.show();
            let _ = main.unminimize();
            let _ = main.set_focus();
        } else {
            s.panel_mode = false;
            // Minimising hands focus back to the window underneath, normally the game.
            let _ = main.minimize();
            if s.game && s.settings.enabled && !s.blocked {
                if let Some(w) = self.window() {
                    self.position(&w, &s);
                    show(&w, true);
                    s.visible = true;
                }
            }
        }
    }

    /// The overlay page reports how tall its content is, in logical pixels.
    pub fn set_height(&self, height: f64) {
        let Ok(mut s) = self.state.lock() else { return };
        s.height = Some(height.clamp(40.0, 800.0));
        if let Some(w) = self.app.get_webview_window(LABEL) {
            self.position(&w, &s);
        }
    }

    pub fn status(&self, hotkey: &str, hotkey_message: Option<String>) -> OverlayStatus {
        let s = self.state.lock();
        OverlayStatus {
            visible: s.as_ref().is_ok_and(|s| s.visible),
            blocked_by_exclusive: s.as_ref().is_ok_and(|s| s.game && s.blocked && s.settings.enabled),
            hotkey: hotkey.to_owned(),
            hotkey_message,
            // What `update` was last given, which includes the game profile's layout.
            preset: s.as_ref().ok().map(|s| s.settings.preset),
            // Filled in by the collector, which owns the widget feed.
            widget_installed: false,
        }
    }

    /// The overlay window, created on first use.
    fn window(&self) -> Option<WebviewWindow> {
        if let Some(w) = self.app.get_webview_window(LABEL) {
            return Some(w);
        }
        let builder = WebviewWindowBuilder::new(&self.app, LABEL, WebviewUrl::App("overlay.html".into()))
            .title("FrameCulprit overlay")
            .inner_size(WIDTH, INITIAL_HEIGHT)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            // `transparent` turns focus back on; the overlay must never take focus from the game.
            .focused(false)
            .focusable(false)
            .visible(false);
        let w = crate::webview_options(&self.app, builder).build().ok()?;
        let _ = w.set_ignore_cursor_events(true);
        if let Ok(hwnd) = w.hwnd() {
            unsafe {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize);
            }
        }
        Some(w)
    }

    fn position(&self, w: &WebviewWindow, s: &State) {
        let Ok(hwnd) = w.hwnd() else { return };
        let (monitor, scale) = monitor_and_scale(s.monitor);
        let size = (
            (WIDTH * scale).round() as u32,
            (s.height.unwrap_or(INITIAL_HEIGHT) * scale).round() as u32,
        );
        let (x, y) = place(s.settings.corner, monitor, size, scale);
        unsafe {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, size.0 as i32, size.1 as i32, SWP_NOACTIVATE);
        }
    }
}

/// Shows without activating, so the game keeps keyboard and mouse focus.
fn show(w: &WebviewWindow, visible: bool) {
    if let Ok(hwnd) = w.hwnd() {
        unsafe {
            let _ = ShowWindow(HWND(hwnd.0), if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
}

/// The game's monitor (or the primary one) and its DPI scale.
fn monitor_and_scale(rect: Option<Rect>) -> (Rect, f64) {
    unsafe {
        let hmon = match rect {
            Some((l, t, r, b)) => {
                let rc = windows::Win32::Foundation::RECT { left: l, top: t, right: r, bottom: b };
                MonitorFromRect(&rc, MONITOR_DEFAULTTOPRIMARY)
            }
            None => MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
        };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let m = if GetMonitorInfoW(hmon, &mut info).as_bool() {
            let r = info.rcMonitor;
            (r.left, r.top, r.right, r.bottom)
        } else {
            rect.unwrap_or((0, 0, 1920, 1080))
        };
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (m, dx as f64 / 96.0)
    }
}
