//! Tuning in the app. Once a second it works out what every fan and the graphics card should run at and sends
//! that to the sensor sidecar, which writes it (and puts everything back if these messages stop). It runs the 15 s
//! "Keep these settings?" countdown, and notices crashes and graphics driver resets.
//!
//! Nothing is written unless the user turned tuning on and FrameCulprit runs as administrator. A marker file exists
//! while anything other than stock is applied: finding it at start means FrameCulprit or Windows stopped while
//! tuned, so everything is reset and "Apply when FrameCulprit starts" is turned off. The reset needs administrator
//! rights, so the marker stays until a run that has them has sent it.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use frameculprit_core::protocol::{Command, FanApply, GpuApply, TuningCaps};
use frameculprit_core::settings::Settings;
use frameculprit_core::snapshot::{SensorFeed, primary_gpu};
use frameculprit_core::tuning::{
    Applied, CRASH_NOTICE, CRASH_NOTICE_NOT_ADMIN, FanEngine, FanGroup, FanSet, FanTarget, FanView, GpuTune, Safety,
    Temps, Tick, TuningGpuView, TuningSettings, TuningState, TuningStatus, driver_reset_notice, other_vendor_text,
};
use tauri::{AppHandle, Emitter, Manager};

use crate::{AppState, settings_store};

const TICK: Duration = Duration::from_secs(1);
/// A failed write is shown this long.
const ERROR_SHOWN: Duration = Duration::from_secs(20);
const NOT_ADMIN: &str = "Tuning needs FrameCulprit running as administrator.";

pub struct Tuning {
    inner: Mutex<Inner>,
    marker: Option<PathBuf>,
    admin: bool,
    wake: Mutex<Sender<()>>,
    woken: Mutex<Option<Receiver<()>>>,
}

#[derive(Default)]
struct Inner {
    applied: Applied,
    safety: Safety,
    engine: FanEngine,
    seq: u64,
    /// The card's settings last sent, so `seq` changes only with them.
    sent_gpu: Option<GpuTune>,
    /// The sidecar run tuning was turned on in.
    generation: Option<u64>,
    /// The start-up decision (apply the saved settings or not) is made.
    started: bool,
    /// FrameCulprit stopped while tuned last time: reset everything the sidecar can reach, once.
    recover: bool,
    notice: Option<String>,
    error: Option<(String, Instant)>,
    status: TuningStatus,
}

impl Tuning {
    /// `crashed`: the marker was found at start (see [`crashed_last_time`]).
    pub fn new(marker: Option<PathBuf>, crashed: bool, admin: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        // Only an elevated run can put the hardware back, so only that run may say it did.
        let notice = crashed.then(|| if admin { CRASH_NOTICE } else { CRASH_NOTICE_NOT_ADMIN }.to_owned());
        let inner = Inner { recover: crashed, notice, ..Default::default() };
        Self { inner: Mutex::new(inner), marker, admin, wake: Mutex::new(tx), woken: Mutex::new(Some(rx)) }
    }

    pub fn spawn(app: AppHandle) {
        thread::Builder::new()
            .name("tuning".into())
            .spawn(move || {
                let Some(state) = app.try_state::<Arc<AppState>>().map(|s| s.inner().clone()) else { return };
                let Some(rx) = state.tuning.woken.lock().ok().and_then(|mut r| r.take()) else { return };
                loop {
                    state.tuning.tick(&app, &state);
                    // A command from the UI wakes the loop early, so "Apply" and "Reset" take effect at once.
                    let _ = rx.recv_timeout(TICK);
                }
            })
            .expect("spawn tuning");
    }

    fn wake(&self) {
        if let Ok(tx) = self.wake.lock() {
            let _ = tx.send(());
        }
    }

    pub fn status(&self) -> TuningStatus {
        self.inner.lock().map(|i| i.status.clone()).unwrap_or_default()
    }

    fn tick(&self, app: &AppHandle, state: &AppState) {
        let now = now_ms();
        let settings = state.settings.lock().map(|s| s.tuning.clone()).unwrap_or_default();
        let feed = state.sidecar.feed();
        let profile_set =
            state.sessions.current_profile().and_then(|p| p.fan_set).filter(|n| settings.set(n).is_some());
        let mut save: Option<TuningSettings> = None;
        let Ok(mut i) = self.inner.lock() else { return };

        if !settings.enabled {
            if i.generation.take().is_some() {
                state.sidecar.send(&Command::Tuning { enabled: false, fans: false });
            }
            i.applied = Applied::default();
            i.safety.stock();
            i.engine.forget();
            i.sent_gpu = None;
            self.set_marker(false, i.recover);
            i.status = TuningStatus {
                fan_sets: settings.fan_sets.clone(),
                default_set: settings.fan_set.clone(),
                ..Default::default()
            };
            return;
        }

        // A new sidecar (first start, a restart, or a crash) needs tuning turned on again.
        if i.generation != Some(feed.generation) && state.sidecar.send(&Command::Tuning { enabled: true, fans: true }) {
            i.generation = Some(feed.generation);
            i.sent_gpu = None;
        }
        let caps = feed.tuning_caps.clone();
        let gpu_caps = caps.as_ref().and_then(|c| c.gpus.first().cloned());
        // A sidecar that stopped reading its commands was killed without putting anything back.
        if state.sidecar.take_killed_hung() {
            i.recover = true;
        }

        if let Some(caps) = &caps {
            if i.recover && self.admin {
                log::info!("tuning: a run stopped while tuned; resetting everything to stock");
                // The marker goes only once the reset is on its way; if it isn't, the next tick or start tries
                // again. Whatever is applied now is written again after the reset.
                if state.sidecar.send(&Command::Reset { all: true }) {
                    i.recover = false;
                    i.sent_gpu = None;
                }
            }
            if !i.started {
                i.started = true;
                let same_card =
                    settings.gpu.is_stock() || gpu_caps.as_ref().map(|g| &g.name) == settings.gpu_name.as_ref();
                if settings.apply_at_start && settings.proven && self.admin && same_card && !settings.is_stock() {
                    log::info!("tuning: applying the saved settings ({})", settings.gpu.describe());
                    i.applied = Applied::from_settings(&settings);
                    i.safety.running_since(now);
                }
            }

            let events = state.sidecar.take_tuning_events();
            if events.driver_reset && !i.applied.gpu.is_stock() {
                log::warn!("tuning: the graphics driver reset while {} was applied", i.applied.gpu.describe());
                i.notice = Some(driver_reset_notice(&i.applied.gpu));
                i.applied.gpu = GpuTune::default();
                i.safety.stock();
                let mut t = settings.clone();
                t.gpu = GpuTune::default();
                t.apply_at_start = false;
                t.proven = false;
                save = Some(t);
            }
            if events.watchdog {
                log::warn!("tuning: the sensor helper went back to stock because FrameCulprit stopped answering");
            }
            if let Some(e) = events.error {
                i.error = Some((e, Instant::now()));
            }

            if let Tick::Revert(previous) = i.safety.tick(now) {
                log::info!("tuning: not kept within 15 s, reverting");
                i.applied = previous;
            }

            let gpu = gpu_caps.as_ref().map(|g| {
                let tune = i.applied.gpu.clamped(&g.caps);
                if i.sent_gpu != Some(tune) {
                    i.seq += 1;
                    i.sent_gpu = Some(tune);
                }
                GpuApply {
                    index: g.index,
                    seq: i.seq,
                    power_limit_w: tune.power_limit_w,
                    core_offset_mhz: tune.core_offset_mhz,
                    mem_offset_mhz: tune.mem_offset_mhz,
                }
            });

            let temps = temps(&feed);
            let set = if i.applied.fans_on {
                i.applied
                    .trial_set
                    .clone()
                    .or_else(|| profile_set.as_deref().and_then(|n| settings.set(n)).cloned())
                    .or_else(|| settings.set(&settings.fan_set).cloned())
            } else {
                None
            };
            if set.is_none() {
                i.engine.forget();
            }
            let fans: Vec<FanApply> = caps
                .fans
                .iter()
                .map(|f| {
                    let target = set
                        .as_ref()
                        .and_then(|s| s.setting(&f.id))
                        .map_or(FanTarget::Auto, |s| i.engine.target(s, &temps));
                    FanApply {
                        id: f.id.clone(),
                        pct: match target {
                            FanTarget::Auto => None,
                            FanTarget::Pct(p) => Some(p),
                        },
                    }
                })
                .collect();

            if self.admin {
                // Every second, changed or not: it's the sidecar's heartbeat.
                state.sidecar.send(&Command::Apply { gpu, fans });
                self.set_marker(!i.applied.is_stock(), i.recover);
            }
        }

        if i.error.as_ref().is_some_and(|(_, at)| at.elapsed() > ERROR_SHOWN) {
            i.error = None;
        }
        let shown = save.as_ref().unwrap_or(&settings);
        i.status = self.build_status(&i, shown, caps.as_ref(), &feed, profile_set, now);
        drop(i);

        if let Some(t) = save {
            let _ = update_settings(app, state, |s| *s = t);
        }
    }

    fn build_status(
        &self,
        i: &Inner,
        settings: &TuningSettings,
        caps: Option<&TuningCaps>,
        feed: &SensorFeed,
        profile_set: Option<String>,
        now: f64,
    ) -> TuningStatus {
        let read = feed.sample.as_ref().and_then(|s| s.tuning.as_ref());
        let temps = temps(feed);
        let vendor = feed.inventory.as_ref().and_then(|inv| primary_gpu(&inv.gpus)).map(|g| g.vendor.clone());
        let gpu = caps.and_then(|c| c.gpus.first()).map(|g| {
            let now = read.and_then(|r| r.gpus.iter().find(|s| s.index == g.index));
            TuningGpuView {
                name: g.name.clone(),
                caps: g.caps,
                power_limit_w: now.and_then(|n| n.power_limit_w),
                core_offset_mhz: now.map_or(0, |n| n.core_offset_mhz),
                mem_offset_mhz: now.map_or(0, |n| n.mem_offset_mhz),
            }
        });
        let fans = caps
            .map(|c| {
                c.fans
                    .iter()
                    .map(|f| {
                        let now = read.and_then(|r| r.fans.iter().find(|s| s.id == f.id));
                        FanView {
                            id: f.id.clone(),
                            name: f.name.clone(),
                            group: match f.group.as_str() {
                                "gpu" => FanGroup::Gpu,
                                "motherboard" => FanGroup::Motherboard,
                                _ => FanGroup::Other,
                            },
                            rpm: now.and_then(|n| n.rpm),
                            pct: now.and_then(|n| n.pct),
                            min_pct: f.min_pct,
                            max_pct: f.max_pct,
                            controlled: now.is_some_and(|n| n.controlled),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let from_profile = profile_set.is_some() && i.applied.trial_set.is_none();
        TuningStatus {
            state: match (self.admin, caps.is_some()) {
                (false, _) => TuningState::NeedsAdmin,
                (true, false) => TuningState::Starting,
                (true, true) => TuningState::Ready,
            },
            message: caps.and_then(|c| c.message.clone()),
            notice: i.notice.clone(),
            error: i.error.as_ref().map(|(e, _)| e.clone()),
            enabled: settings.enabled,
            apply_at_start: settings.apply_at_start,
            proven: settings.proven,
            fan_sets: settings.fan_sets.clone(),
            default_set: settings.fan_set.clone(),
            vendor_note: if gpu.is_none() { vendor.as_deref().and_then(other_vendor_text) } else { None },
            gpu,
            fans,
            applied_gpu: i.applied.gpu,
            fans_on: i.applied.fans_on,
            fan_set: i
                .applied
                .trial_set
                .as_ref()
                .map(|s| s.name.clone())
                .or(profile_set)
                .unwrap_or_else(|| settings.fan_set.clone()),
            fan_set_from_profile: from_profile,
            trial_set: i.applied.trial_set.clone(),
            cpu_c: temps.cpu,
            gpu_c: temps.gpu,
            gpu_hotspot_c: temps.gpu_hotspot,
            keep_s: i.safety.seconds_left(now),
            custom: !i.applied.is_stock(),
        }
    }

    // ---------- Commands from the UI ----------

    fn ready(&self, i: &Inner) -> Result<(), String> {
        if !self.admin {
            return Err(NOT_ADMIN.into());
        }
        if i.status.state != TuningState::Ready {
            return Err("The sensor helper hasn't reported what it can control yet. Try again in a moment.".into());
        }
        Ok(())
    }

    /// Tries new settings; they're undone in 15 s unless kept.
    pub fn apply(&self, gpu: GpuTune, fans_on: bool, set: FanSet) -> Result<(), String> {
        let mut i = self.inner.lock().map_err(|e| e.to_string())?;
        self.ready(&i)?;
        let gpu = match &i.status.gpu {
            Some(g) => gpu.clamped(&g.caps),
            None => GpuTune::default(),
        };
        let set = TuningSettings { fan_sets: vec![set], ..Default::default() }.sanitized().fan_sets.remove(0);
        let previous = std::mem::replace(&mut i.applied, Applied { gpu, fans_on, trial_set: Some(set) });
        i.safety.propose(previous, now_ms());
        i.error = None;
        log::info!("tuning: trying {} with fans {}", gpu.describe(), if fans_on { "on" } else { "on Auto" });
        drop(i);
        self.wake();
        Ok(())
    }

    /// Keeps what's being tried and saves it.
    pub fn keep(&self, app: &AppHandle, state: &AppState) -> Result<Settings, String> {
        let mut i = self.inner.lock().map_err(|e| e.to_string())?;
        let stock = i.applied.is_stock();
        if !i.safety.keep(stock, now_ms()) {
            return Err("Too late: the change was already undone.".into());
        }
        let applied = i.applied.clone();
        i.applied.trial_set = None;
        let card = i.status.gpu.as_ref().map(|g| g.name.clone());
        drop(i);
        log::info!("tuning: kept {}", applied.gpu.describe());
        update_settings(app, state, |t| {
            t.gpu = applied.gpu;
            t.gpu_name = card.or(t.gpu_name.take());
            t.fans_on = applied.fans_on;
            if let Some(set) = applied.trial_set {
                t.fan_set = set.name.clone();
                match t.fan_sets.iter_mut().find(|s| s.name == set.name) {
                    Some(existing) => *existing = set,
                    None => t.fan_sets.push(set),
                }
            }
            t.proven = false;
        })
    }

    /// Undoes what's being tried now.
    pub fn revert(&self) {
        if let Ok(mut i) = self.inner.lock()
            && let Some(previous) = i.safety.revert()
        {
            i.applied = previous;
        }
        self.wake();
    }

    /// Everything back to stock now, and saved that way. Fan sets are kept.
    pub fn reset(&self, app: &AppHandle, state: &AppState) -> Result<Settings, String> {
        if let Ok(mut i) = self.inner.lock() {
            i.applied = Applied::default();
            i.safety.stock();
        }
        self.wake();
        log::info!("tuning: reset to stock");
        update_settings(app, state, |t| {
            t.gpu = GpuTune::default();
            t.fans_on = false;
            t.proven = false;
        })
    }

    /// Turns tuning on or off, and applying the saved settings at start.
    pub fn set_options(
        &self,
        app: &AppHandle,
        state: &AppState,
        enabled: bool,
        apply_at_start: bool,
    ) -> Result<Settings, String> {
        let settings = update_settings(app, state, |t| {
            t.enabled = enabled;
            t.apply_at_start = apply_at_start;
        })?;
        state.sidecar.set_tuning(enabled);
        self.wake();
        Ok(settings)
    }

    pub fn delete_set(&self, app: &AppHandle, state: &AppState, name: &str) -> Result<Settings, String> {
        let in_use = self.inner.lock().map(|i| i.applied.fans_on && i.status.fan_set == name).unwrap_or(false);
        if in_use {
            return Err("That set is running now. Switch to another set first.".into());
        }
        update_settings(app, state, |t| {
            if t.fan_sets.len() > 1 {
                t.fan_sets.retain(|s| s.name != name);
            }
        })
    }

    pub fn dismiss_notice(&self) {
        if let Ok(mut i) = self.inner.lock() {
            i.notice = None;
            i.status.notice = None;
        }
    }

    /// A game session ended: settings that ran long enough without trouble have survived a session.
    pub fn session_ended(&self, app: &AppHandle, state: &AppState) {
        let survived = self.inner.lock().map(|i| i.safety.survived(now_ms())).unwrap_or(false);
        let proven = state.settings.lock().map(|s| s.tuning.proven).unwrap_or(true);
        if survived && !proven {
            log::info!("tuning: the settings survived a session; they can be applied at start");
            let _ = update_settings(app, state, |t| t.proven = true);
        }
    }

    /// FrameCulprit is closing cleanly: back to stock now, and no crash marker.
    pub fn shutdown(&self, app: &AppHandle, state: &AppState) {
        self.session_ended(app, state);
        let (tuned, recovering) =
            self.inner.lock().map(|i| (!i.applied.is_stock(), i.recover)).unwrap_or((false, true));
        if tuned && self.admin {
            state.sidecar.send(&Command::Reset { all: false });
        }
        self.set_marker(false, recovering);
    }

    /// `recovering`: the marker is from a run that stopped while tuned and nothing has been reset yet, so it must
    /// stay whatever this run has applied.
    fn set_marker(&self, on: bool, recovering: bool) {
        let Some(path) = &self.marker else { return };
        if recovering {
            return;
        }
        match (on, path.exists()) {
            (true, false) => {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(path, b"FrameCulprit tuning is applied. If this file is here when FrameCulprit starts, it stopped while tuned.");
            }
            (false, true) => {
                let _ = std::fs::remove_file(path);
            }
            _ => {}
        }
    }
}

/// Whether the previous run stopped while tuning was applied. The marker stays until an elevated run has sent the
/// reset (see [`Tuning::tick`]): a run without administrator rights can't put anything back.
pub fn crashed_last_time(marker: Option<&PathBuf>) -> bool {
    marker.is_some_and(|path| path.exists())
}

/// Changes the saved tuning settings, keeps the in-memory copy in step and tells the windows.
fn update_settings(app: &AppHandle, state: &AppState, f: impl FnOnce(&mut TuningSettings)) -> Result<Settings, String> {
    let settings = settings_store::update(app, state, |s| f(&mut s.tuning))?;
    let _ = app.emit("settings", &settings);
    Ok(settings)
}

fn temps(feed: &SensorFeed) -> Temps {
    let sample = feed.sample.as_ref();
    let gpu = feed
        .inventory
        .as_ref()
        .and_then(|inv| primary_gpu(&inv.gpus))
        .and_then(|g| sample?.gpus.iter().find(|s| s.id == g.id));
    Temps {
        cpu: sample.and_then(|s| s.cpu.as_ref()).and_then(|c| c.temp_c),
        gpu: gpu.and_then(|g| g.temp_c),
        gpu_hotspot: gpu.and_then(|g| g.hotspot_c),
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("frameculprit-tuning-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("tuning-applied")
    }

    #[test]
    fn unit_the_marker_follows_what_is_applied() {
        let path = marker("follows");
        let tuning = Tuning::new(Some(path.clone()), false, true);
        tuning.set_marker(true, false);
        assert!(crashed_last_time(Some(&path)), "written while tuned");
        tuning.set_marker(false, false);
        assert!(!crashed_last_time(Some(&path)), "removed at stock");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn unit_a_crash_marker_survives_a_run_that_cannot_reset() {
        let path = marker("survives");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"x").unwrap();
        assert!(crashed_last_time(Some(&path)));
        assert!(crashed_last_time(Some(&path)), "looking doesn't remove it");

        // Not elevated: nothing can be reset, so the marker must still be there for the next start, and the notice
        // must not claim everything was put back.
        let tuning = Tuning::new(Some(path.clone()), true, false);
        let (recovering, notice) = tuning.inner.lock().map(|i| (i.recover, i.notice.clone())).unwrap();
        assert!(recovering);
        assert_eq!(notice.as_deref(), Some(CRASH_NOTICE_NOT_ADMIN));
        tuning.set_marker(false, recovering);
        assert!(path.exists());

        // Elevated: the notice may say so, and once the reset is sent the marker can go.
        let tuning = Tuning::new(Some(path.clone()), true, true);
        assert_eq!(tuning.inner.lock().unwrap().notice.as_deref(), Some(CRASH_NOTICE));
        tuning.set_marker(false, false);
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
