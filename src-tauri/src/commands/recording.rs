//! Instant replay and recording.

use std::path::PathBuf;
use std::sync::Arc;

use frameculprit_core::recordings::{self, RecordingFile};
use tauri::{AppHandle, Manager, State};

use crate::{AppState, collector, dashboard, win};

/// Where recordings and clips are saved: the folder chosen on the Recording page, or Videos\FrameCulprit.
fn clips_dir(state: &AppState) -> Result<PathBuf, String> {
    match state.settings.lock().ok().and_then(|s| s.clips.folder.clone()) {
        // The folder is text the user typed: it's only used when it is an existing folder.
        Some(f) if std::path::Path::new(&f).is_dir() => Ok(PathBuf::from(f)),
        Some(f) => Err(format!("The clips folder ({f}) doesn't exist.")),
        None => win::folders::videos(),
    }
}

/// One of FrameCulprit's own recordings in the clips folder, from the name the window sent. Never any other path.
fn own_file(state: &AppState, name: &str) -> Result<PathBuf, String> {
    if !recordings::is_own_file_name(name) {
        return Err("That isn't one of FrameCulprit's recordings.".into());
    }
    let path = clips_dir(state)?.join(name);
    if !path.is_file() {
        return Err("That recording isn't there any more.".into());
    }
    Ok(path)
}

/// The recordings and replay clips in the clips folder, newest first.
#[tauri::command]
pub async fn list_recordings(app: AppHandle) -> Result<Vec<RecordingFile>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = clips_dir(&app.state::<Arc<AppState>>())?;
        let entries = std::fs::read_dir(&dir).map_err(|e| format!("Couldn't read {}: {e}", dir.display()))?;
        let mut list: Vec<RecordingFile> = entries
            .filter_map(|e| {
                let e = e.ok()?;
                let name = e.file_name().into_string().ok()?;
                let (game, saved_ms, kind) = recordings::parse_name(&name)?;
                let meta = e.metadata().ok().filter(|m| m.is_file())?;
                let duration_s = std::fs::File::open(e.path())
                    .ok()
                    .and_then(|f| recordings::mp4_duration_s(&mut std::io::BufReader::new(f)))
                    .map(|d| d as f32);
                Some(RecordingFile { name, game, kind, saved_ms, duration_s, bytes: meta.len() })
            })
            .collect();
        list.sort_by(|a, b| b.saved_ms.total_cmp(&a.saved_ms).then_with(|| a.name.cmp(&b.name)));
        Ok(list)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Plays a recording in the user's own video player.
#[tauri::command]
pub async fn open_recording(app: AppHandle, name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = own_file(&app.state::<Arc<AppState>>(), &name)?;
        win::shell_launch::launch(&path.to_string_lossy(), "")
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Shows a recording in Explorer.
#[tauri::command]
pub async fn reveal_recording(app: AppHandle, name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = own_file(&app.state::<Arc<AppState>>(), &name)?;
        win::folders::reveal(&path.to_string_lossy())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Moves a recording to the Recycle Bin.
#[tauri::command]
pub async fn delete_recording(app: AppHandle, name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = own_file(&app.state::<Arc<AppState>>(), &name)?;
        win::folders::recycle(&path)?;
        log::info!("recording moved to the Recycle Bin: {name}");
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Saves the last seconds of the game (instant replay). Returns the file.
#[tauri::command]
pub async fn save_replay(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Arc<AppState>>().clips.save_replay())
        .await
        .map_err(|e| e.to_string())?
}

/// Starts recording the game, or stops the recording in progress.
#[tauri::command]
pub async fn toggle_recording(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Arc<AppState>>();
        let game = collector::latest(&state).and_then(|s| s.game);
        let cfg = state.settings.lock().map(|s| s.clips.clone()).unwrap_or_default();
        state.clips.toggle_record(game.as_ref(), &cfg)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn dismiss_clip(state: State<'_, Arc<AppState>>) {
    state.clips.dismiss();
}

/// Lets the user choose where clips are saved, with Windows' folder dialog. `None` when they cancelled. The
/// window saves the answer with the rest of the settings.
#[tauri::command]
pub async fn pick_clips_folder(app: AppHandle) -> Result<Option<String>, String> {
    let state = app.state::<Arc<AppState>>();
    let current = state.settings.lock().ok().and_then(|s| s.clips.folder.clone()).map(std::path::PathBuf::from);
    let start = current.filter(|dir| dir.is_dir()).or_else(|| win::folders::videos().ok());
    let owner = app.get_webview_window(dashboard::LABEL).and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize);
    let picked = tauri::async_runtime::spawn_blocking(move || {
        win::folders::pick(owner, "Where should FrameCulprit save clips?", start.as_deref())
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(picked.map(|p| p.to_string_lossy().into_owned()))
}

/// Shows the newest clip in Explorer, or opens the clips folder when there isn't one.
#[tauri::command]
pub async fn reveal_clips(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Arc<AppState>>();
        match state.clips.last_saved() {
            Some(p) if std::path::Path::new(&p).exists() => win::folders::reveal(&p),
            // Only an existing folder is handed to the shell, which would otherwise run whatever the text names.
            _ => win::shell_launch::launch(&clips_dir(&state)?.to_string_lossy(), ""),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
