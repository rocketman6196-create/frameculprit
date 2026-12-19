//! Background apps: closing them for a game and reopening them after.

use std::sync::Arc;

use frameculprit_core::model::{CloseMode, CloseOutcome};
use tauri::{AppHandle, Manager, State};

use crate::AppState;

/// Closes background apps the user confirmed. Waits while they shut down, so it runs off the main thread.
#[tauri::command]
pub async fn close_apps(app: AppHandle, keys: Vec<String>, mode: CloseMode) -> Result<Vec<CloseOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Arc<AppState>>().apps.close(&keys, mode))
        .await
        .map_err(|e| e.to_string())
}

/// Reopens apps closed "until the game ends" right away.
#[tauri::command]
pub async fn reopen_closed_apps(app: AppHandle) -> Result<Vec<CloseOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Arc<AppState>>().apps.reopen_all())
        .await
        .map_err(|e| e.to_string())
}

/// Process names of the apps running now, to suggest in the profile editor.
#[tauri::command]
pub fn running_apps(state: State<'_, Arc<AppState>>) -> Vec<String> {
    state.apps.running_names()
}
