//! What happens when a game starts and ends.
//!
//! At start: apply the game's profile (close apps, lower background priorities, switch power plan) and begin
//! recording. At the end: undo the profile, finish the session report, save it and tell the UI. Everything the
//! profile changed is written to disk first, so a crash can't leave a power plan or priority changed for good.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use frameculprit_core::apps::protection;
use frameculprit_core::csv::{self, SensorRow};
use frameculprit_core::diagnostics::file_timestamp;
use frameculprit_core::footprint::ProcessInfo;
use frameculprit_core::model::{GameView, SessionStatus, Snapshot};
use frameculprit_core::profile::{self, Profile};
use frameculprit_core::ram::is_windows_process;
use frameculprit_core::session::{MIN_SESSION_S, RunEnv, SessionRecorder, SessionReport};
use frameculprit_core::store::Store;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::AppState;
use crate::presentmon::SessionFrames;
use crate::win::{power, priority};

/// What the profile changed, to put back.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Revert {
    power_plan: Option<String>,
    /// (pid, creation time, priority class before)
    priorities: Vec<(u32, i64, u32)>,
}

struct Running {
    game: GameView,
    profile: Option<Profile>,
    recorder: SessionRecorder,
    env: RunEnv,
    /// A row per second, when "Save every session's sensors to CSV" is on.
    sensors: Option<Vec<SensorRow>>,
}

#[derive(Default)]
struct Inner {
    running: Option<Running>,
    actions: Vec<String>,
    last_report: Option<SessionReport>,
}

pub struct GameSessions {
    pub store: Mutex<Option<Store>>,
    revert_path: Option<PathBuf>,
    inner: Mutex<Inner>,
}

impl GameSessions {
    pub fn new(store: Option<Store>, revert_path: Option<PathBuf>) -> Self {
        let s = Self { store: Mutex::new(store), revert_path, inner: Mutex::default() };
        // A previous FrameCulprit crashed mid-game: put things back now.
        s.revert();
        s
    }

    pub fn profiles(&self) -> Vec<Profile> {
        self.store.lock().ok().and_then(|s| s.as_ref().and_then(|s| s.profiles().ok())).unwrap_or_default()
    }

    /// The profile of the running game, if any.
    pub fn current_profile(&self) -> Option<Profile> {
        self.inner.lock().ok().and_then(|i| i.running.as_ref().and_then(|r| r.profile.clone()))
    }

    /// A game was detected. Applies its profile; closing apps happens on another thread so the collector keeps
    /// its pace. `env` is what the session runs on; `log_csv` keeps a row of sensors per second for a CSV.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &self,
        app: &AppHandle,
        game: &GameView,
        processes: &[ProcessInfo],
        own: &HashSet<u32>,
        protected: &[String],
        env: RunEnv,
        log_csv: bool,
    ) {
        let profiles = self.profiles();
        let profile = profile::resolve(&game.exe, &profiles).cloned();
        let mut actions = Vec::new();
        let mut revert = Revert::default();

        if let Some(p) = &profile {
            if let Some(plan) = &p.power_plan {
                let before = power::active();
                if before.as_deref() != Some(plan.as_str()) {
                    match power::set_active(plan) {
                        Ok(()) => {
                            revert.power_plan = before;
                            let name =
                                power::list().into_iter().find(|x| &x.guid == plan).map_or(plan.clone(), |x| x.name);
                            actions.push(format!("Power plan: {name}"));
                        }
                        Err(e) => actions.push(e),
                    }
                }
            }
            let lower: Vec<String> = p.lower_priority.iter().map(|n| n.to_ascii_lowercase()).collect();
            let mut lowered = HashSet::new();
            for proc in processes.iter().filter(|x| lower.contains(&x.name.to_ascii_lowercase())) {
                if proc.pid == game.pid || own.contains(&proc.pid) || is_windows_process(proc) {
                    continue;
                }
                if let Some(before) = priority::lower(proc.pid, proc.create_time) {
                    revert.priorities.push((proc.pid, proc.create_time, before));
                    lowered.insert(proc.name.clone());
                }
            }
            if !lowered.is_empty() {
                let mut names: Vec<String> = lowered.into_iter().collect();
                names.sort();
                actions.push(format!("Lower priority: {}", names.join(", ")));
            }
            self.save_revert(&revert);

            // Closing waits for each app to exit, so it runs on its own thread and reports back.
            // Each app to close: its name, its processes (PID and creation time) and whether it reopens after the game.
            type Close = (String, Vec<(u32, i64)>, bool);
            let mut closes: Vec<Close> = Vec::new();
            for (list, until_end) in [(&p.close_apps, false), (&p.close_until_end, true)] {
                for name in list {
                    let key = name.to_ascii_lowercase();
                    if protection(&key, protected, true, false).is_some() {
                        actions.push(format!("Left {name} running: it's protected."));
                        continue;
                    }
                    let targets: Vec<(u32, i64)> = processes
                        .iter()
                        .filter(|x| x.name.eq_ignore_ascii_case(name))
                        .filter(|x| x.pid != game.pid && !own.contains(&x.pid) && !is_windows_process(x))
                        .map(|x| (x.pid, x.create_time))
                        .collect();
                    if !targets.is_empty() {
                        closes.push((name.clone(), targets, until_end));
                    }
                }
            }
            if !closes.is_empty() {
                let app = app.clone();
                std::thread::spawn(move || {
                    let Some(state) = app.try_state::<Arc<AppState>>() else { return };
                    for (name, targets, until_end) in closes {
                        let o = state.apps.close_for_profile(&name, &targets, until_end);
                        let line = match (o.ok, until_end) {
                            (true, true) => format!("Closed {name} until the game ends"),
                            (true, false) => format!("Closed {name}"),
                            (false, _) => format!("Couldn't close {name}: {}", o.message.unwrap_or_default()),
                        };
                        if let Ok(mut i) = state.sessions.inner.lock() {
                            i.actions.push(line);
                        }
                    }
                });
            }
        }

        if let Ok(mut i) = self.inner.lock() {
            i.actions = actions;
            i.running = Some(Running {
                game: game.clone(),
                profile,
                recorder: SessionRecorder::default(),
                env,
                sensors: log_csv.then(Vec::new),
            });
        }
    }

    /// Once a second while a game runs; `worst_ms` is the longest frame since the last call.
    pub fn tick(&self, snapshot: &Snapshot, worst_ms: Option<f32>) {
        if let Ok(mut i) = self.inner.lock()
            && let Some(r) = i.running.as_mut()
        {
            r.recorder.tick(snapshot, worst_ms);
            if let Some(rows) = r.sensors.as_mut() {
                rows.push(SensorRow::from_snapshot(snapshot));
            }
        }
    }

    /// The game ended. Undoes the profile, then saves and announces the report if the session was long enough.
    pub fn end(&self, frames: SessionFrames, ended_ms: f64) {
        self.revert();
        let Some(r) = self.inner.lock().ok().and_then(|mut i| {
            i.actions.clear();
            i.running.take()
        }) else {
            return;
        };
        let profile_name =
            r.profile.as_ref().map(|p| if p.is_default() { "Default".to_owned() } else { r.game.name.clone() });
        let mut report = r.recorder.finish(
            &r.game.exe,
            &r.game.name,
            r.game.detected_at_ms,
            ended_ms,
            &frames.frames,
            frames.generated,
            frames.stutters,
            frames.causes,
            profile_name,
        );
        if report.duration_s < MIN_SESSION_S {
            return;
        }
        report.env = r.env;
        report.ordinary_checks = frames.ordinary_checks;
        report.ordinary = frames.ordinary;
        let timeline = r.recorder.timeline(frames.stutter_log);
        if let Some(rows) = r.sensors.filter(|rows| !rows.is_empty()) {
            let stamp = file_timestamp((report.started_ms / 1000.0) as u64);
            match crate::win::folders::documents("Sessions") {
                Ok(dir) => {
                    let path = dir.join(format!("{}.csv", csv::file_stem(&report.game_name, &stamp, "sensors")));
                    match std::fs::write(&path, csv::sensors_csv(&rows)) {
                        Ok(()) => report.files.push(path.to_string_lossy().into_owned()),
                        Err(e) => log::warn!("couldn't write {}: {e}", path.display()),
                    }
                }
                Err(e) => log::warn!("{e}"),
            }
        }
        let saved = self
            .store
            .lock()
            .ok()
            .and_then(|s| s.as_ref().and_then(|s| s.add_session(&report, timeline.as_ref()).ok()))
            .unwrap_or(report);
        if let Ok(mut i) = self.inner.lock() {
            i.last_report = Some(saved.clone());
        }
    }

    pub fn status(&self, detected_cap: Option<f32>, avg_fps: Option<f32>) -> SessionStatus {
        let Ok(i) = self.inner.lock() else { return SessionStatus::default() };
        let profile = i.running.as_ref().and_then(|r| r.profile.as_ref());
        SessionStatus {
            profile: profile.map(|p| {
                if p.is_default() {
                    "Default".into()
                } else {
                    i.running.as_ref().map_or(String::new(), |r| r.game.name.clone())
                }
            }),
            actions: i.actions.clone(),
            cap_reminder: profile::cap_reminder(profile.and_then(|p| p.fps_cap), detected_cap, avg_fps),
            last_report: i.last_report.clone(),
        }
    }

    fn save_revert(&self, r: &Revert) {
        let Some(path) = &self.revert_path else { return };
        if r.power_plan.is_none() && r.priorities.is_empty() {
            let _ = std::fs::remove_file(path);
        } else if let Ok(json) = serde_json::to_string(r) {
            let _ = std::fs::write(path, json);
        }
    }

    /// Puts back whatever the last profile changed. Safe to call any time; does nothing if there's nothing saved.
    pub fn revert(&self) {
        let Some(path) = &self.revert_path else { return };
        let Some(r) = std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str::<Revert>(&s).ok()) else {
            return;
        };
        if let Some(plan) = &r.power_plan {
            let _ = power::set_active(plan);
        }
        for (pid, created, class) in &r.priorities {
            // Only if it's still the same process; an exited one needs nothing.
            let _ = priority::set(*pid, *created, *class);
        }
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crash left a power plan switched: the next start puts it back.
    #[test]
    fn reverts_a_saved_power_plan_on_start() {
        let dir = std::env::temp_dir().join(format!("frameculprit-revert-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("revert-after-game.json");
        let current = power::active().unwrap();
        // "Restore" the plan that's already active, so the test changes nothing on this PC.
        std::fs::write(
            &path,
            serde_json::to_string(&Revert {
                power_plan: Some(current.clone()),
                priorities: vec![(u32::MAX - 3, 0, 0x20)],
            })
            .unwrap(),
        )
        .unwrap();
        GameSessions::new(None, Some(path.clone()));
        assert!(!path.exists(), "the revert file is consumed");
        assert_eq!(power::active().unwrap(), current);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
