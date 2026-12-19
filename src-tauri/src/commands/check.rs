//! The PC check.

use frameculprit_core::setup::{SettingsPage, SetupReport};

use crate::setup;

/// The PC check. Read-only; about 50 ms, so off the main thread.
#[tauri::command]
pub async fn run_setup_check() -> Result<SetupReport, String> {
    tauri::async_runtime::spawn_blocking(setup::run).await.map_err(|e| e.to_string())
}

/// Opens the Windows Settings page a check names.
#[tauri::command]
pub async fn open_settings_page(page: SettingsPage) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || setup::open(page)).await.map_err(|e| e.to_string())?
}
