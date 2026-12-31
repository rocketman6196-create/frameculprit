//! Session history, A/B compare, share images and per-game profiles.

use std::sync::Arc;

use frameculprit_core::insights::{self, GameInsights};
use frameculprit_core::model::PowerPlan;
use frameculprit_core::profile::Profile;
use frameculprit_core::session::{SessionReport, SessionReportView};
use frameculprit_core::timeline::Timeline;
use tauri::State;

use crate::{AppState, win};

#[tauri::command]
pub async fn list_sessions(
    state: State<'_, Arc<AppState>>,
    game_exe: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<SessionReport>, String> {
    let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
    let store = store.as_ref().ok_or("Session history isn't available (the database couldn't be opened).")?;
    store.sessions(game_exe.as_deref(), limit.unwrap_or(200)).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn session_report(state: State<'_, Arc<AppState>>, id: i64) -> Result<Option<SessionReportView>, String> {
    let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
    let store = store.as_ref().ok_or("Session history isn't available.")?;
    let Some(report) = store.session(id).map_err(|e| e.to_string())? else { return Ok(None) };
    let previous = store.previous(&report).map_err(|e| e.to_string())?;
    Ok(Some(SessionReportView::new(report, previous)))
}

/// How a session went over time; `None` for one saved before timelines were.
#[tauri::command]
pub async fn session_timeline(state: State<'_, Arc<AppState>>, id: i64) -> Result<Option<Timeline>, String> {
    let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
    store.as_ref().ok_or("Session history isn't available.")?.timeline(id).map_err(|e| e.to_string())
}

/// What keeps coming back in a game, and how its frame rate went over the latest sessions.
#[tauri::command]
pub async fn game_insights(state: State<'_, Arc<AppState>>, game_exe: String) -> Result<GameInsights, String> {
    let sessions = {
        let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
        let store = store.as_ref().ok_or("Session history isn't available.")?;
        store.comparable_sessions(&game_exe, insights::MAX_SESSIONS).map_err(|e| e.to_string())?
    };
    let protected = state.settings.lock().map(|s| s.protected_apps.clone()).unwrap_or_default();
    let processes = win::ntquery::NtQuery::new().processes().unwrap_or_default();
    Ok(insights::insights(&sessions, |app| insights::blocked(app, &processes, &protected)))
}

#[tauri::command]
pub async fn delete_session(state: State<'_, Arc<AppState>>, id: i64) -> Result<(), String> {
    let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
    store.as_ref().ok_or("Session history isn't available.")?.delete_session(id).map_err(|e| e.to_string())
}

/// Report `a` with `b` alongside, for A/B: any two reports.
#[tauri::command]
pub async fn compare_reports(
    state: State<'_, Arc<AppState>>,
    a: i64,
    b: i64,
) -> Result<Option<SessionReportView>, String> {
    let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
    let store = store.as_ref().ok_or("Session history isn't available.")?;
    let (Some(a), Some(b)) =
        (store.session(a).map_err(|e| e.to_string())?, store.session(b).map_err(|e| e.to_string())?)
    else {
        return Ok(None);
    };
    Ok(Some(SessionReportView::new(a, Some(b))))
}

/// Shows one of a report's CSV files in Explorer. Takes the report and an index, never a path from the UI.
#[tauri::command]
pub async fn reveal_report_file(state: State<'_, Arc<AppState>>, id: i64, index: usize) -> Result<(), String> {
    let path = {
        let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
        let store = store.as_ref().ok_or("Session history isn't available.")?;
        let report = store.session(id).map_err(|e| e.to_string())?.ok_or("That report was deleted.")?;
        report.files.get(index).cloned().ok_or("That file isn't part of the report.")?
    };
    if !std::path::Path::new(&path).exists() {
        return Err("The file was moved or deleted.".into());
    }
    tauri::async_runtime::spawn_blocking(move || win::folders::reveal(&path)).await.map_err(|e| e.to_string())?
}

/// Saves a share image the UI drew (PNG bytes) to Pictures\FrameCulprit and shows it in Explorer.
#[tauri::command]
pub async fn save_share_card(png: Vec<u8>, name: String) -> Result<String, String> {
    if png.len() < 8 || png[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] || png.len() > 20_000_000 {
        return Err("That isn't a PNG image.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let stem = frameculprit_core::csv::file_stem(
            &name,
            &frameculprit_core::diagnostics::file_timestamp(
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            ),
            "FrameCulprit",
        );
        let path = win::folders::pictures()?.join(format!("{stem}.png"));
        std::fs::write(&path, png).map_err(|e| e.to_string())?;
        let shown = path.to_string_lossy().into_owned();
        let _ = win::folders::reveal(&shown);
        Ok(shown)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_profiles(state: State<'_, Arc<AppState>>) -> Result<Vec<Profile>, String> {
    Ok(state.sessions.profiles())
}

/// Saves a profile. It takes effect the next time that game starts.
#[tauri::command]
pub async fn save_profile(state: State<'_, Arc<AppState>>, profile: Profile) -> Result<Profile, String> {
    let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
    store
        .as_ref()
        .ok_or("Profiles aren't available (the database couldn't be opened).")?
        .save_profile(&profile)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_power_plans() -> Result<Vec<PowerPlan>, String> {
    Ok(win::power::list())
}
