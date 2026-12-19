//! Fan curves and graphics card tuning, and the NVIDIA driver's FPS cap.

use std::sync::Arc;

use frameculprit_core::settings::Settings;
use tauri::{AppHandle, Manager, State};

use crate::{AppState, collector, limiter};

/// Tries new tuning settings; they're undone after 15 s unless kept.
#[tauri::command]
pub fn tuning_apply(
    state: State<'_, Arc<AppState>>,
    gpu: frameculprit_core::tuning::GpuTune,
    fans_on: bool,
    set: frameculprit_core::tuning::FanSet,
) -> Result<(), String> {
    state.tuning.apply(gpu, fans_on, set)
}

#[tauri::command]
pub fn tuning_keep(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<Settings, String> {
    state.tuning.keep(&app, &state)
}

#[tauri::command]
pub fn tuning_revert(state: State<'_, Arc<AppState>>) {
    state.tuning.revert();
}

#[tauri::command]
pub fn tuning_reset(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<Settings, String> {
    state.tuning.reset(&app, &state)
}

/// Off the main thread: turning tuning on or off restarts the sensor helper, which can take a few seconds.
#[tauri::command]
pub async fn tuning_options(app: AppHandle, enabled: bool, apply_at_start: bool) -> Result<Settings, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Arc<AppState>>();
        state.tuning.set_options(&app, &state, enabled, apply_at_start)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn tuning_delete_set(app: AppHandle, state: State<'_, Arc<AppState>>, name: String) -> Result<Settings, String> {
    state.tuning.delete_set(&app, &state, &name)
}

#[tauri::command]
pub fn tuning_dismiss_notice(state: State<'_, Arc<AppState>>) {
    state.tuning.dismiss_notice();
}

/// Whether this game can have a driver FPS cap (NVIDIA), and the cap the driver applies now.
#[tauri::command]
pub async fn driver_cap_status(
    state: State<'_, Arc<AppState>>,
    exe: String,
) -> Result<frameculprit_core::limiter::DriverCapStatus, String> {
    let vendor = collector::latest(&state).and_then(|s| s.gpu.map(|g| g.vendor));
    tauri::async_runtime::spawn_blocking(move || limiter::status(&exe, vendor.as_deref()))
        .await
        .map_err(|e| e.to_string())
}

/// Writes (or removes, with `None`) the game's FPS cap in the NVIDIA driver. May show one UAC prompt.
#[tauri::command]
pub async fn set_driver_cap(exe: String, fps: Option<u32>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || limiter::set(&exe, fps)).await.map_err(|e| e.to_string())?
}
