//! Closing background apps on the user's request, and reopening the ones closed "until the game ends".
//!
//! Every request is checked against the latest app table here, not just in the UI: a protected app, the game,
//! Windows or FrameCulprit itself can never be closed through this, whatever the caller sends.

use std::path::PathBuf;
use std::sync::Mutex;

use frameculprit_core::apps::split_command_line;
use frameculprit_core::model::{AppAction, AppRow, AppsView, CloseMode, CloseOutcome};
use serde::{Deserialize, Serialize};

use crate::win::close::{self, Refusal};
use crate::win::{procinfo, shell_launch};

/// An app to reopen when the game ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Relaunch {
    name: String,
    path: String,
    args: String,
}

pub struct AppControl {
    /// The table as last shown; requests are validated against it.
    latest: Mutex<AppsView>,
    pending: Mutex<Vec<Relaunch>>,
    /// Pending reopens are saved here, so a crash can't leave a sync client closed for good.
    store: Option<PathBuf>,
}

impl AppControl {
    pub fn new(store: Option<PathBuf>) -> Self {
        let pending = store
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default();
        Self { latest: Mutex::new(AppsView::default()), pending: Mutex::new(pending), store }
    }

    pub fn set_latest(&self, view: &AppsView) {
        if let Ok(mut l) = self.latest.lock() {
            *l = view.clone();
        }
    }

    /// Process names of the apps in the table right now, for the profile editor's suggestions.
    pub fn running_names(&self) -> Vec<String> {
        self.latest.lock().map(|l| l.rows.iter().map(|r| r.exe.clone()).collect()).unwrap_or_default()
    }

    /// Display names of the apps waiting to be reopened.
    pub fn pending_names(&self) -> Vec<String> {
        self.pending.lock().map(|p| p.iter().map(|r| r.name.clone()).collect()).unwrap_or_default()
    }

    /// Closes the apps with these keys. Blocks while apps shut down, so call it off the UI thread.
    pub fn close(&self, keys: &[String], mode: CloseMode) -> Vec<CloseOutcome> {
        let rows: Vec<AppRow> = self.latest.lock().map(|l| l.rows.clone()).unwrap_or_default();
        keys.iter()
            .map(|key| {
                let Some(row) = rows.iter().find(|r| &r.key == key) else {
                    return outcome(key, key, Err(no_force("It's no longer running.")));
                };
                if row.action == AppAction::Protected {
                    return outcome(
                        key,
                        &row.name,
                        Err(no_force("It's on the protected list, so FrameCulprit won't close it.")),
                    );
                }
                if mode == CloseMode::UntilGameEnds && row.action != AppAction::CloseUntilGameEnds {
                    return outcome(key, &row.name, Err(no_force("Only sync apps can be closed until the game ends.")));
                }
                // A sync app that's forced closed during a game still comes back afterwards.
                let reopen = mode == CloseMode::UntilGameEnds
                    || (mode == CloseMode::Force && row.action == AppAction::CloseUntilGameEnds);
                let relaunch = reopen.then(|| relaunch_info(&row.name, &row.targets)).flatten();
                if reopen && relaunch.is_none() {
                    return outcome(
                        key,
                        &row.name,
                        Err(no_force("FrameCulprit couldn't find how to reopen it, so it left it running.")),
                    );
                }
                let result = match mode {
                    CloseMode::Force => close::force(&row.targets),
                    _ => close::graceful(&row.targets),
                };
                if let (Ok(()), Some(r)) = (&result, relaunch) {
                    self.add_pending(r);
                }
                outcome(key, &row.name, result)
            })
            .collect()
    }

    /// Reopens everything closed until the game ended. Called when the game exits, when FrameCulprit exits, at
    /// startup (after a crash) and from the "Reopen now" button.
    pub fn reopen_all(&self) -> Vec<CloseOutcome> {
        let list = self.pending.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
        if list.is_empty() {
            return Vec::new();
        }
        let mut failed = Vec::new();
        let outcomes = list
            .into_iter()
            .map(|r| {
                let result = shell_launch::launch(&r.path, &r.args).map_err(no_force);
                if result.is_err() {
                    failed.push(r.clone());
                }
                outcome(&r.name.to_ascii_lowercase(), &r.name, result)
            })
            .collect();
        // Keep failures so the next attempt (or the next start) tries again.
        if let Ok(mut p) = self.pending.lock() {
            p.extend(failed);
        }
        self.save();
        outcomes
    }

    /// Closes an app a game profile lists. The caller has already checked it isn't protected and isn't the game.
    /// With `until_end`, it's reopened when the game exits, like "Close until game ends".
    pub fn close_for_profile(&self, name: &str, targets: &[(u32, i64)], until_end: bool) -> CloseOutcome {
        let key = name.to_ascii_lowercase();
        let relaunch = until_end.then(|| relaunch_info(name, targets)).flatten();
        if until_end && relaunch.is_none() {
            return outcome(
                &key,
                name,
                Err(no_force("FrameCulprit couldn't find how to reopen it, so it left it running.")),
            );
        }
        let result = close::graceful(targets);
        if let (Ok(()), Some(r)) = (&result, relaunch) {
            self.add_pending(r);
        }
        outcome(&key, name, result)
    }

    fn add_pending(&self, r: Relaunch) {
        if let Ok(mut p) = self.pending.lock()
            && !p.iter().any(|x| x.path.eq_ignore_ascii_case(&r.path))
        {
            p.push(r);
        }
        self.save();
    }

    fn save(&self) {
        let Some(path) = &self.store else { return };
        let list = self.pending.lock().map(|p| p.clone()).unwrap_or_default();
        if list.is_empty() {
            let _ = std::fs::remove_file(path);
        } else if let Ok(json) = serde_json::to_string_pretty(&list) {
            let _ = std::fs::write(path, json);
        }
    }
}

/// How to start the app again: the oldest process is its main one.
fn relaunch_info(name: &str, targets: &[(u32, i64)]) -> Option<Relaunch> {
    let &(pid, created) = targets.iter().min_by_key(|t| t.1)?;
    let path = procinfo::image_path(pid, created)?;
    let cmd = procinfo::command_line(pid, created).unwrap_or_default();
    let (_, args) = split_command_line(&cmd);
    Some(Relaunch { name: name.to_owned(), path, args: args.to_owned() })
}

fn no_force(message: impl Into<String>) -> Refusal {
    Refusal { message: message.into(), can_force: false }
}

fn outcome(key: &str, name: &str, result: Result<(), Refusal>) -> CloseOutcome {
    let (message, can_force) = match result {
        Ok(()) => (None, false),
        Err(r) => (Some(r.message), r.can_force),
    };
    CloseOutcome { key: key.to_owned(), name: name.to_owned(), ok: message.is_none(), message, can_force }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A pending reopen survives a restart (as after a crash) and runs through Explorer.
    #[test]
    fn pending_reopens_persist_and_run() {
        let dir = std::env::temp_dir().join(format!("frameculprit-appctl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = dir.join("reopen-after-game.json");
        let marker = dir.join("reopened.txt");

        let ctl = AppControl::new(Some(store.clone()));
        let ps = format!(r"{}\System32\WindowsPowerShell\v1.0\powershell.exe", std::env::var("WINDIR").unwrap());
        let args =
            format!("-NoProfile -WindowStyle Hidden -Command \"Set-Content -Path '{}' -Value ok\"", marker.display());
        ctl.add_pending(Relaunch { name: "Test Sync".into(), path: ps, args });
        assert!(store.exists());

        let restarted = AppControl::new(Some(store.clone()));
        assert_eq!(restarted.pending_names(), vec!["Test Sync".to_owned()]);
        let outcomes = restarted.reopen_all();
        assert!(outcomes.iter().all(|o| o.ok), "{outcomes:?}");
        assert!(restarted.pending_names().is_empty());
        assert!(!store.exists(), "nothing left to reopen");

        let deadline = Instant::now() + Duration::from_secs(15);
        while !marker.exists() {
            assert!(Instant::now() < deadline, "the app was never reopened");
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_protected_and_unknown_apps() {
        let ctl = AppControl::new(None);
        let row = |key: &str, action| AppRow {
            key: key.into(),
            name: key.into(),
            exe: key.into(),
            processes: 1,
            cpu_pct: 0.0,
            gpu_pct: None,
            ram_mb: 0.0,
            impact: frameculprit_core::model::Impact::Low,
            reason: String::new(),
            action,
            protection: None,
            bulk_safe: false,
            // A PID that can't belong to a real process, in case a check ever slipped through.
            targets: vec![(u32::MAX - 3, 0)],
        };
        ctl.set_latest(&AppsView {
            rows: vec![row("discord.exe", AppAction::Protected), row("chrome.exe", AppAction::Close)],
            ..AppsView::default()
        });
        let out = ctl.close(&["discord.exe".into(), "gone.exe".into()], CloseMode::Force);
        assert!(out.iter().all(|o| !o.ok && !o.can_force));
        assert!(out[0].message.as_deref().unwrap().contains("protected"));
        let out = ctl.close(&["chrome.exe".into()], CloseMode::UntilGameEnds);
        assert!(out[0].message.as_deref().unwrap().contains("Only sync apps"));
    }
}
