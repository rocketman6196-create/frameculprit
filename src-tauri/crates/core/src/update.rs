//! Auto-update state shown in the UI, and when to check.
//! Updates come from GitHub Releases, are verified against the public key in `tauri.conf.json`, and are
//! downloaded in the background. They're only installed when the user clicks, and never while a game runs.

use serde::Serialize;
use ts_rs::TS;

/// How often FrameCulprit looks for a new version while it runs.
pub const CHECK_EVERY_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
/// The first automatic check waits this long after start, so it never competes with startup.
pub const FIRST_CHECK_AFTER_MS: f64 = 60.0 * 1000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum UpdateState {
    /// Not checked yet.
    #[default]
    Idle,
    Checking,
    Downloading,
    /// Downloaded and verified; installs when the user clicks.
    Ready,
    UpToDate,
    Error,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateStatus {
    pub state: UpdateState,
    /// The version running now.
    pub current: String,
    /// The new version, while downloading or ready.
    pub version: Option<String>,
    /// Release notes of the new version.
    pub notes: Option<String>,
    /// Download progress, 0–100, while downloading.
    pub progress_pct: Option<f32>,
    /// What went wrong, in plain English.
    pub message: Option<String>,
    /// Unix ms of the last finished check.
    pub checked_ms: Option<f64>,
}

/// Whether an automatic check is due. `last_ms` is the last check (finished or failed), `None` before the first.
pub fn check_due(enabled: bool, started_ms: f64, last_ms: Option<f64>, now_ms: f64) -> bool {
    if !enabled {
        return false;
    }
    match last_ms {
        None => now_ms - started_ms >= FIRST_CHECK_AFTER_MS,
        Some(last) => now_ms - last >= CHECK_EVERY_MS,
    }
}

/// Why an update can't be installed right now, or `None` when it can.
pub fn install_blocked(status: &UpdateStatus, game_running: bool) -> Option<&'static str> {
    if status.state != UpdateState::Ready {
        Some("No update is ready to install.")
    } else if game_running {
        Some("FrameCulprit won't restart while a game is running. Close the game first.")
    } else {
        None
    }
}

/// Turns an updater error into a sentence for the UI. The detail goes to the log.
pub fn friendly_error(detail: &str) -> String {
    let d = detail.to_ascii_lowercase();
    if d.contains("signature") {
        "The download didn't match FrameCulprit's signature, so it wasn't installed.".into()
    } else if d.contains("404") || d.contains("not found") || d.contains("valid release json") {
        // GitHub answers 404 until the first release is published.
        "No release has been published yet.".into()
    } else if d.contains("dns")
        || d.contains("connect")
        || d.contains("timed out")
        || d.contains("network")
        || d.contains("request")
    {
        "Couldn't reach GitHub. Check your connection and try again.".into()
    } else {
        "Couldn't check for updates. Try again later.".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_check_waits_a_minute_then_daily() {
        assert!(!check_due(true, 0.0, None, 30_000.0));
        assert!(check_due(true, 0.0, None, 60_000.0));
        assert!(!check_due(true, 0.0, Some(100_000.0), 100_000.0 + CHECK_EVERY_MS - 1.0));
        assert!(check_due(true, 0.0, Some(100_000.0), 100_000.0 + CHECK_EVERY_MS));
        assert!(!check_due(false, 0.0, None, 1e12), "turned off in settings");
    }

    #[test]
    fn never_installs_during_a_game() {
        let ready = UpdateStatus { state: UpdateState::Ready, ..Default::default() };
        assert_eq!(install_blocked(&ready, false), None);
        assert!(install_blocked(&ready, true).unwrap().contains("game"));
        let checking = UpdateStatus { state: UpdateState::Checking, ..Default::default() };
        assert!(install_blocked(&checking, false).is_some());
    }

    #[test]
    fn errors_read_as_sentences() {
        assert!(
            friendly_error("Could not fetch a valid release JSON from the remote: 404 Not Found")
                .contains("No release")
        );
        assert!(friendly_error("Could not fetch a valid release JSON from the remote").contains("No release"));
        assert!(friendly_error("signature verification failed").contains("signature"));
        assert!(friendly_error("error sending request for url (https://github.com/..)").contains("connection"));
        assert!(friendly_error("something else").contains("later"));
    }
}
