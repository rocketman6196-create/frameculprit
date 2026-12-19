//! The DLSS comparison on the Live page. Results arrive in the snapshot's `dlss`.

use std::sync::Arc;

use frameculprit_core::dlss::DlssMode;
use tauri::State;

use crate::AppState;

/// Measures the running game in one mode: a countdown to get back into it, then half a minute of its frames.
#[tauri::command]
pub async fn dlss_measure(state: State<'_, Arc<AppState>>, mode: DlssMode) -> Result<(), String> {
    state.dlss.start(mode, &state.capture)
}

#[tauri::command]
pub async fn dlss_cancel(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.capture.cancel_measure();
    Ok(())
}

/// Forgets the results of the game on show.
#[tauri::command]
pub async fn dlss_clear(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.dlss.clear(&state.sessions)
}
