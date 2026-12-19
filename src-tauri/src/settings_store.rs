//! Persists settings as JSON in the app config directory.
//!
//! Every change after start-up goes through [`update`], which holds one lock from reading the current settings to
//! renaming the new file into place. The settings change from three places (the settings page, tuning on its own
//! thread, and the frame capture permission), and without that lock one writer could save an older copy over
//! another's change.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use frameculprit_core::settings::Settings;
use tauri::{AppHandle, Manager};

use crate::AppState;

const FILE: &str = "settings.json";
/// A copy of a settings file that couldn't be read in full, so nothing in it is lost.
const BACKUP: &str = "settings.json.bad";

static GATE: Mutex<()> = Mutex::new(());

fn gate() -> MutexGuard<'static, ()> {
    GATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn path(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_config_dir().ok()?.join(FILE))
}

pub struct Loaded {
    pub settings: Settings,
    /// Something in the file was lost: a sentence for the user.
    pub problem: Option<String>,
}

pub fn load(app: &AppHandle) -> Loaded {
    match path(app) {
        Some(path) => load_from(&path),
        None => Loaded { settings: Settings::default(), problem: None },
    }
}

fn load_from(path: &Path) -> Loaded {
    let json = match std::fs::read_to_string(path) {
        Ok(json) => json,
        // No file yet: the first run.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Loaded { settings: Settings::default(), problem: None };
        }
        Err(e) => {
            log::warn!("settings: {} couldn't be read ({e}); using defaults", path.display());
            let problem =
                format!("The settings file couldn't be opened ({e}), so every setting is at its default for now.");
            return Loaded { settings: Settings::default(), problem: Some(problem) };
        }
    };
    let loaded = Settings::load_json(&json);
    let problem = loaded.problem(BACKUP);
    if problem.is_some() {
        let backup = path.with_file_name(BACKUP);
        match std::fs::write(&backup, &json) {
            Ok(()) => log::warn!(
                "settings: not everything could be read (lost: {:?}); the original is in {}",
                loaded.dropped,
                backup.display()
            ),
            Err(e) => log::warn!(
                "settings: not everything could be read (lost: {:?}) and no copy could be kept: {e}",
                loaded.dropped
            ),
        }
    }
    Loaded { settings: loaded.settings, problem }
}

/// Writes the settings file. After start-up use [`update`], which also keeps the in-memory copy in step.
pub fn save(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let _gate = gate();
    write(&path(app).ok_or("No settings folder is available.")?, settings)
}

fn write(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    // Write then rename so a crash mid-write can't leave a truncated file.
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Changes the settings: the current ones are handed to `change`, cleaned up, saved, and become the in-memory
/// copy. Nothing changes if saving fails. One change at a time.
pub fn update(app: &AppHandle, state: &AppState, change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
    let _gate = gate();
    let mut settings = state.settings.lock().map(|s| s.clone()).map_err(|e| e.to_string())?;
    change(&mut settings);
    let settings = settings.sanitized();
    write(&path(app).ok_or("No settings folder is available.")?, &settings)?;
    if let Ok(mut current) = state.settings.lock() {
        *current = settings.clone();
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("frameculprit-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn unit_a_missing_file_is_a_first_run_without_a_problem() {
        let dir = temp_dir("missing");
        let loaded = load_from(&dir.join(FILE));
        assert_eq!(loaded.settings, Settings::default());
        assert_eq!(loaded.problem, None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unit_a_file_with_a_bad_value_keeps_the_rest_and_a_copy_of_the_original() {
        let dir = temp_dir("bad");
        let file = dir.join(FILE);
        let original = r#"{"tempUnit":"f","overlay":{"corner":"middle"},"protectedApps":["Spotify.exe"]}"#;
        std::fs::write(&file, original).unwrap();
        let loaded = load_from(&file);
        assert_eq!(loaded.settings.protected_apps, vec!["Spotify.exe".to_owned()]);
        assert!(loaded.problem.unwrap().contains("overlay.corner"));
        assert_eq!(std::fs::read_to_string(dir.join(BACKUP)).unwrap(), original);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unit_written_settings_read_back_and_leave_no_temporary_file() {
        let dir = temp_dir("write");
        let file = dir.join("nested").join(FILE);
        let settings = Settings { start_with_windows: true, ..Default::default() };
        write(&file, &settings).unwrap();
        assert_eq!(load_from(&file).settings, settings);
        assert!(!file.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
