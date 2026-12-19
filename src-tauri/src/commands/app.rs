//! The window's basics: the live snapshot, settings, notices and errors, admin rights, updates, diagnostics and links.

use std::sync::Arc;

use frameculprit_core::hotkey;
use frameculprit_core::links::Link;
use frameculprit_core::model::Snapshot;
use frameculprit_core::settings::Settings;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{AppState, collector, diag, logging, settings_store, updater, win};

#[tauri::command]
pub fn get_snapshot(state: State<'_, Arc<AppState>>) -> Option<Snapshot> {
    collector::latest(&state)
}

#[tauri::command]
pub fn get_settings(state: State<'_, Arc<AppState>>) -> Settings {
    state.settings.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Saves the settings the UI edited. Off the main thread: turning the kernel driver on or off restarts the sensor
/// helper, which can take a few seconds.
#[tauri::command]
pub async fn set_settings(app: AppHandle, settings: Settings) -> Result<Settings, String> {
    tauri::async_runtime::spawn_blocking(move || apply_settings(&app, settings)).await.map_err(|e| e.to_string())?
}

pub fn apply_settings(app: &AppHandle, incoming: Settings) -> Result<Settings, String> {
    let state = app.state::<Arc<AppState>>();
    let incoming = incoming.sanitized();
    let was_on = state.settings.lock().map(|s| s.start_with_windows).unwrap_or(false);
    if incoming.start_with_windows != was_on {
        win::autostart::set(incoming.start_with_windows, true)?;
    }
    let settings = settings_store::update(app, &state, |current| {
        // Tuning settings change through the tuning commands only (and by themselves, after a crash or a driver
        // reset), so the UI's copy, which may be older, never overwrites them.
        let tuning = std::mem::take(&mut current.tuning);
        *current = incoming;
        current.tuning = tuning;
    })?;
    state.sidecar.set_no_driver(settings.disable_driver);
    state.hotkey.set(hotkey::parse(&settings.overlay.hotkey).ok());
    state.clip_save_hotkey.set(hotkey::parse(&settings.clips.save_hotkey).ok());
    state.clip_record_hotkey.set(hotkey::parse(&settings.clips.record_hotkey).ok());
    // The overlay window reads the preset and temperature unit from here.
    let _ = app.emit("settings", &settings);
    Ok(settings)
}

/// What went wrong before the window was there to show it. Each notice is handed over once.
#[tauri::command]
pub fn take_notices(state: State<'_, Arc<AppState>>) -> Vec<String> {
    state.notices.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default()
}

/// The window's own errors (a command that failed, a page that crashed), so they reach the log file that a bug
/// report includes.
#[tauri::command]
pub fn log_ui_error(message: String) {
    let text: String = message.chars().take(2000).collect();
    log::error!("window: {text}");
}

/// Adds the user to "Performance Log Users" (one UAC prompt) so frame capture works without admin after the
/// next sign-in. Runs off the main thread because it waits for the prompt.
#[tauri::command]
pub async fn allow_frame_capture(app: AppHandle) -> Result<Settings, String> {
    tauri::async_runtime::spawn_blocking(win::perf_log_users::request_membership)
        .await
        .map_err(|e| e.to_string())??;
    let state = app.state::<Arc<AppState>>();
    settings_store::update(&app, &state, |s| s.perf_log_users_requested = true)
}

#[tauri::command]
pub fn relaunch_as_admin(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let elevated = win::elevation::relaunch_as_admin()?;

    // `tauri dev` stops the dev server as soon as this process exits, which would leave the elevated copy
    // with nothing to load. In debug builds, hand over and stay alive (hidden) until the elevated copy exits.
    if let (true, Some(elevated)) = (cfg!(debug_assertions), elevated) {
        win::instance::release();
        state.sidecar.stop();
        state.capture.stop();
        state.activity.stop();
        state.ping.stop();
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.hide();
        }
        std::thread::spawn(move || {
            elevated.wait();
            app.exit(0);
        });
        return Ok(());
    }

    app.exit(0);
    Ok(())
}

/// The overlay page reports its content height. Async so it never runs on the main thread, which the overlay
/// manager may be waiting on while it creates the window.
#[tauri::command]
pub async fn overlay_resize(state: State<'_, Arc<AppState>>, height: f64) -> Result<(), String> {
    state.overlay.set_height(height);
    Ok(())
}

/// Looks for a new version now (Settings → About). The result arrives with the next snapshot.
#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<(), String> {
    updater::check(&app).await;
    Ok(())
}

/// Installs the downloaded update: FrameCulprit closes, the installer runs and starts the new version.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Arc<AppState>>();
        let game_running = collector::latest(&state).is_some_and(|s| s.game.is_some());
        updater::install(&state, game_running)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Text for a bug report: versions, hardware, permissions and the last crash, without the user's name.
#[tauri::command]
pub async fn diagnostics(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || diag::collect(&app.state::<Arc<AppState>>()))
        .await
        .map_err(|e| e.to_string())
}

/// Opens one of FrameCulprit's own web pages in the browser.
#[tauri::command]
pub async fn open_link(link: Link) -> Result<(), String> {
    let url = link.url().ok_or("That page doesn't exist yet.")?;
    tauri::async_runtime::spawn_blocking(move || win::shell_launch::launch(&url, ""))
        .await
        .map_err(|e| e.to_string())?
}

/// The links that lead somewhere, so the UI can leave out a button for a page that doesn't exist yet.
#[tauri::command]
pub fn available_links() -> Vec<Link> {
    Link::ALL.into_iter().filter(|l| l.url().is_some()).collect()
}

#[tauri::command]
pub async fn open_logs_folder() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(logging::open_dir).await.map_err(|e| e.to_string())?
}
