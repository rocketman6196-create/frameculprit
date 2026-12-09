//! Checks GitHub Releases for a new version at start (after a minute) and once a day, downloads it in the
//! background, and installs it when the user clicks "Restart to update", never while a game runs.
//! The download is verified against the public key in `tauri.conf.json` before it's installed.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use frameculprit_core::update::{self, UpdateState, UpdateStatus};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::AppState;

pub struct Updater {
    status: Mutex<UpdateStatus>,
    ready: Mutex<Option<(Update, Vec<u8>)>>,
    busy: AtomicBool,
}

impl Updater {
    pub fn new() -> Self {
        Self {
            status: Mutex::new(UpdateStatus { current: env!("CARGO_PKG_VERSION").into(), ..Default::default() }),
            ready: Mutex::new(None),
            busy: AtomicBool::new(false),
        }
    }

    pub fn status(&self) -> UpdateStatus {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn set(&self, f: impl FnOnce(&mut UpdateStatus)) {
        if let Ok(mut s) = self.status.lock() {
            f(&mut s);
        }
    }
}

/// Automatic checks. Development builds never check on their own (there's no release for them).
pub fn spawn(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    let started = now_ms();
    std::thread::Builder::new()
        .name("updater".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(30));
                let Some(state) = app.try_state::<Arc<AppState>>() else { continue };
                let enabled = state.settings.lock().map(|s| s.check_updates).unwrap_or(false);
                let status = state.updater.status();
                // Once one is downloaded there's nothing more to do until the user installs it.
                if status.state == UpdateState::Ready {
                    continue;
                }
                if update::check_due(enabled, started, status.checked_ms, now_ms()) {
                    tauri::async_runtime::block_on(check(&app));
                }
            }
        })
        .expect("spawn updater");
}

/// Looks for a new version and downloads it. Safe to call while a check is already running (it returns).
pub async fn check(app: &AppHandle) {
    let state = app.state::<Arc<AppState>>().inner().clone();
    let u = &state.updater;
    if u.busy.swap(true, Ordering::AcqRel) {
        return;
    }
    u.set(|s| {
        s.state = UpdateState::Checking;
        s.message = None;
    });
    let result = check_and_download(app, &state).await;
    u.set(|s| {
        s.checked_ms = Some(now_ms());
        match result {
            Ok(Some(())) => s.state = UpdateState::Ready,
            Ok(None) => {
                s.state = UpdateState::UpToDate;
                s.version = None;
                s.notes = None;
            }
            Err(e) => {
                log::warn!("update check failed: {e}");
                s.state = UpdateState::Error;
                s.message = Some(update::friendly_error(&e));
            }
        }
        s.progress_pct = None;
    });
    u.busy.store(false, Ordering::Release);
}

async fn check_and_download(app: &AppHandle, state: &Arc<AppState>) -> Result<Option<()>, String> {
    let exit_app = app.clone();
    let updater = app
        .updater_builder()
        // The installer exits FrameCulprit with `process::exit`, which skips the normal exit event.
        .on_before_exit(move || crate::shutdown(&exit_app))
        .build()
        .map_err(|e| e.to_string())?;
    let Some(found) = updater.check().await.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    log::info!("update {} found, downloading", found.version);
    state.updater.set(|s| {
        s.state = UpdateState::Downloading;
        s.version = Some(found.version.clone());
        s.notes = found.body.clone();
        s.progress_pct = Some(0.0);
    });
    let mut received = 0usize;
    let bytes = found
        .download(
            |chunk, total| {
                received += chunk;
                if let Some(total) = total.filter(|t| *t > 0) {
                    let pct = (received as f64 / total as f64 * 100.0).min(100.0) as f32;
                    state.updater.set(|s| s.progress_pct = Some(pct));
                }
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;
    log::info!("update {} downloaded ({} bytes)", found.version, bytes.len());
    if let Ok(mut ready) = state.updater.ready.lock() {
        *ready = Some((found, bytes));
    }
    Ok(Some(()))
}

/// Verifies and runs the downloaded installer, which closes FrameCulprit and starts the new version.
pub fn install(state: &AppState, game_running: bool) -> Result<(), String> {
    let status = state.updater.status();
    if let Some(why) = update::install_blocked(&status, game_running) {
        return Err(why.into());
    }
    let ready = state.updater.ready.lock().map_err(|e| e.to_string())?;
    let (found, bytes) = ready.as_ref().ok_or("No update is ready to install.")?;
    log::info!("installing update {}", found.version);
    // On success this doesn't return: the installer takes over.
    found.install(bytes).map_err(|e| {
        log::error!("update install failed: {e}");
        update::friendly_error(&e.to_string())
    })
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}
