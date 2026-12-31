//! Once per second: read OS counters, merge the latest sidecar sample, and emit a snapshot to the UI.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use frameculprit_core::apps::{AppInput, AppTracker};
use frameculprit_core::bottleneck::{Engine, EngineInput};

use frameculprit_core::cpu;
use frameculprit_core::drives::{self, DriveInput, VolumeInput};
use frameculprit_core::footprint::{self, FootprintTracker, ProcessInfo};
use frameculprit_core::games::{Foreground, GameDetector};
use frameculprit_core::model::{AppsView, CaptureState, Footprint, GameView, NetView, Protection, Snapshot};
use frameculprit_core::net::{NetInput, NetTracker};
use frameculprit_core::presentmon::PresentMode;
use frameculprit_core::ram;
use frameculprit_core::snapshot::{OsGpu, OsSample, SensorFeed, SnapshotBuilder, add_os_gpus, busiest_gpu_load};
use tauri::{AppHandle, Emitter, Manager};

use crate::win::{
    adapters, elevation, foreground,
    gpu_engine::GpuEngines,
    memory,
    netetw::NetTrace,
    netio,
    ntquery::NtQuery,
    pdh::{Pdh, PhysicalDisks},
    perf_log_users, procinfo, registry, storage,
};
use crate::{AppState, dashboard, overlay};

pub const TELEMETRY_EVENT: &str = "telemetry";
pub const FRAMES_EVENT: &str = "frames";
/// The overlay's own copies of the events, so the dashboard's WebView isn't woken for them while it sleeps.
const OVERLAY_TELEMETRY_EVENT: &str = "overlay:telemetry";
const OVERLAY_FRAMES_EVENT: &str = "overlay:frames";
/// The frame-time graph gets new frames this often while a game is being captured.
const FRAMES_TICK: Duration = Duration::from_millis(250);
const TICK: Duration = Duration::from_secs(1);
const MB: f32 = 1024.0 * 1024.0;
/// A failed reopen of apps closed until the game ended is retried this often.
const REOPEN_RETRY: Duration = Duration::from_secs(60);
/// A hard drive that did I/O this recently is spinning, so reading its temperature won't wake it.
const DRIVE_AWAKE: Duration = Duration::from_secs(60);
/// Starting the per-app network trace is retried this often after it failed.
const NET_TRACE_RETRY: Duration = Duration::from_secs(60);

pub fn spawn(app: AppHandle, state: Arc<AppState>) {
    let (frames_app, frames_state) = (app.clone(), state.clone());
    thread::Builder::new().name("collector".into()).spawn(move || run(app, state)).expect("spawn collector");
    thread::Builder::new()
        .name("frames-emitter".into())
        .spawn(move || {
            loop {
                if let Some(batch) = frames_state.capture.take_batch(|qpc_ms| frames_state.activity.explain(qpc_ms)) {
                    emit(&frames_app, FRAMES_EVENT, OVERLAY_FRAMES_EVENT, &batch);
                }
                thread::sleep(FRAMES_TICK);
            }
        })
        .expect("spawn frames emitter");
}

fn run(app: AppHandle, state: Arc<AppState>) {
    // PDH handles aren't Send, so everything is created on this thread.
    let mut nt = NtQuery::new();
    let pdh = Pdh::open();
    let is_admin = elevation::is_elevated();
    let cpu_name = registry::cpu_name();
    let own_pid = std::process::id();

    // Group membership only changes when the user signs in again, so once is enough.
    let in_perf_log_users = perf_log_users::is_member();
    let mut detector = GameDetector::default();
    let mut custom_games = Vec::new();
    let mut game: Option<GameView> = None;
    let mut game_key: Option<(u32, i64)> = None;

    let mut pawn_io_version = registry::pawn_io_version();
    let mut builder = SnapshotBuilder::default();
    let mut tracker = FootprintTracker::default();
    let mut prev_cores = None;
    let mut prev_tick: Option<Instant> = None;
    let mut ticks: u64 = 0;
    let mut engine = Engine::default();
    let mut gpu_engines = GpuEngines::open();
    let mut gpu_adapters = adapters::list();
    let mut app_tracker = AppTracker::default();
    // Process name -> the app's own description, looked up once per app.
    let mut app_names: HashMap<String, Option<String>> = HashMap::new();
    let mut last_reopen: Option<Instant> = None;
    let mut net_tracker = NetTracker::default();
    let mut net_trace: Option<NetTrace> = None;
    let mut net_trace_error: Option<String> = None;
    let mut net_trace_tried: Option<Instant> = None;
    let mut game_monitor: Option<(i32, i32, i32, i32)> = None;
    let mut disk_counters = PhysicalDisks::open();
    let mut drive_list: Vec<storage::DriveInfo> = Vec::new();
    let mut volumes: Vec<storage::Volume> = Vec::new();
    let mut drive_temps: HashMap<u32, storage::DriveTemp> = HashMap::new();
    // When each drive last did any I/O, so idle hard drives aren't woken just to read their temperature.
    let mut drive_active: HashMap<u32, Instant> = HashMap::new();
    let mut recorder = recorder();

    loop {
        let tick = Instant::now();

        // PawnIO can be installed while FrameCulprit runs; re-check occasionally.
        if ticks % 30 == 29 {
            pawn_io_version = registry::pawn_io_version();
            // A graphics driver that restarts comes back under a new id.
            gpu_adapters = adapters::list();
        }

        let processes = nt.processes().unwrap_or_default();
        let cores = nt.processor_times().unwrap_or_default();
        let cpu_load = prev_cores.as_deref().and_then(|p| cpu::load(p, &cores));
        let logical_cpus = cores.len().max(1);
        prev_cores = Some(cores);

        let counters = pdh.as_ref().map(|p| p.sample()).unwrap_or_default();
        let mem = memory::status().unwrap_or_default();
        let used = mem.total_bytes.saturating_sub(mem.available_bytes);

        let (cpu_delta, own_bytes, own_count) = tracker.update(own_pid, &processes);
        let wall_100ns = prev_tick.map_or(0, |p| (tick - p).as_nanos() as i64 / 100);
        prev_tick = Some(tick);

        let settings = state.settings.lock().map(|s| s.clone()).unwrap_or_default();
        let mut feed = state.sidecar.feed();
        // Windows fills in the GPUs the sensor helper can't list: integrated graphics, without its driver.
        let gpu_use = gpu_engines.as_mut().and_then(GpuEngines::sample);
        let os_gpus: Vec<OsGpu> = gpu_adapters
            .iter()
            .map(|a| {
                let memory = gpu_use.as_ref().and_then(|u| u.memory_mb_by_adapter.get(&a.luid));
                OsGpu {
                    load_pct: gpu_use.as_ref().map(|u| u.load_by_adapter.get(&a.luid).copied().unwrap_or(0.0)),
                    dedicated_used_mb: memory.map(|m| m.0),
                    shared_used_mb: memory.map(|m| m.1),
                    ..a.clone()
                }
            })
            .collect();
        add_os_gpus(&mut feed, &os_gpus, now_ms());

        if settings.custom_games != custom_games {
            custom_games = settings.custom_games.clone();
            detector.set_custom(&custom_games);
        }
        let fg_window = foreground::foreground();
        let detected = detect_game(&mut detector, &processes, &feed, fg_window).cloned();
        let key = detected.as_ref().map(|g| (g.pid, g.create_time));
        let own: HashSet<u32> = footprint::descendants(own_pid, &processes).iter().map(|p| p.pid).collect();
        if key != game_key {
            game_key = key;
            // Finish the old session before the capture moves on and discards its frames.
            if game.is_some() {
                state.sessions.end(state.capture.take_session(), now_ms());
                state.tuning.session_ended(&app, &state);
            }
            game = detected.map(|g| GameView {
                name: g.name,
                exe: g.exe,
                pid: g.pid,
                detected_at_ms: now_ms(),
                source: g.source,
            });
            state.capture.set_target(game.as_ref().map(|g| g.pid));
            state.dlss.set_game(game.as_ref(), &state.capture, &state.sessions);
            state.activity.set_game(game.as_ref().map(|g| (g.pid, g.name.clone())));
            if let Some(g) = &game {
                let gpu = latest(&state).and_then(|s| s.gpu.map(|g| g.name));
                let env = crate::runenv::collect(g.pid, gpu.as_deref());
                state.sessions.start(
                    &app,
                    g,
                    &processes,
                    &own,
                    &settings.protected_apps,
                    env,
                    settings.log_sessions_csv,
                );
            }
        }
        let game_pid = game.as_ref().map(|g| g.pid);
        let profile = state.sessions.current_profile();

        let os = OsSample {
            t_ms: now_ms(),
            is_admin,
            pawn_io_installed: pawn_io_version.is_some(),
            pawn_io_version: pawn_io_version.clone(),
            driver_disabled: settings.disable_driver,
            cpu_name: cpu_name.clone(),
            cpu_load,
            clock_mhz: counters
                .base_mhz
                .zip(counters.performance_pct)
                .and_then(|(base, perf)| cpu::effective_clock_mhz(base, perf)),
            mem_total_bytes: mem.total_bytes,
            mem_available_bytes: mem.available_bytes,
            ram_split: (!processes.is_empty()).then(|| ram::split(used, &processes, game_pid)),
            top_app: ram::top_app(&processes, game_pid, &own),
            paging_pages_per_sec: counters.pages_input_per_sec,
            footprint: Some(Footprint {
                cpu_pct: footprint::cpu_pct(cpu_delta, wall_100ns, logical_cpus),
                ram_mb: own_bytes as f32 / MB,
                processes: own_count,
            }),
            frame_capture_allowed: is_admin || in_perf_log_users,
            perf_log_users_pending: settings.perf_log_users_requested && !in_perf_log_users && !is_admin,
            game: game.clone(),
            frames: game.is_some().then(|| state.capture.view()),
        };

        let mut snapshot = builder.build(&os, &feed);
        let mut input = EngineInput::from_snapshot(&snapshot);
        // Decision 7: the cap is detected, or taken from the profile when detection finds none.
        if input.cap_fps.is_none() {
            input.cap_fps = profile.as_ref().and_then(|p| p.fps_cap).map(|c| c as f32);
        }
        if let (Some(out), true) = (recorder.as_mut(), input.game_pid.is_some())
            && serde_json::to_writer(&mut *out, &input).is_ok()
        {
            let _ = out.write_all(b"\n").and_then(|_| out.flush());
        }
        snapshot.verdict = engine.tick(input);

        let mut apps = app_tracker.tick(&AppInput {
            processes: &processes,
            gpu_by_pid: gpu_use.as_ref().map(|u| &u.by_pid),
            wall_100ns,
            logical_cpus,
            game_pid,
            own: &own,
            protected: &settings.protected_apps,
            verdict: snapshot.verdict.kind,
        });
        name_apps(&mut apps, &mut app_names);
        apps.closed_until_game_ends = state.apps.pending_names();
        state.apps.set_latest(&apps);
        if game.is_none()
            && !apps.closed_until_game_ends.is_empty()
            && last_reopen.is_none_or(|t| t.elapsed() > REOPEN_RETRY)
        {
            last_reopen = Some(Instant::now());
            let s = state.clone();
            thread::spawn(move || s.apps.reopen_all());
        }

        state.ping.set_target(settings.ping_host.clone());
        let allowed = is_admin || in_perf_log_users;
        if allowed && net_trace.is_none() && net_trace_tried.is_none_or(|t| t.elapsed() > NET_TRACE_RETRY) {
            net_trace_tried = Some(Instant::now());
            match NetTrace::start() {
                Ok(t) => (net_trace, net_trace_error) = (Some(t), None),
                Err(e) => net_trace_error = Some(e),
            }
        }
        let per_pid = net_trace.as_ref().map(NetTrace::take);
        let mut net = net_tracker.tick(&NetInput {
            processes: &processes,
            adapter_bytes: netio::in_out_bytes(),
            dt_s: wall_100ns as f64 / 10_000_000.0,
            per_pid: per_pid.as_ref(),
            game_pid,
            own: &own,
        });
        net.ping = state.ping.view();
        net.per_app_message = match (&net_trace, allowed) {
            (Some(_), _) => None,
            (None, false) => {
                Some("Run as admin, or allow frame timing without admin, to see which apps use the network.".into())
            }
            (None, true) => net_trace_error.clone(),
        };
        name_net_apps(&mut net, &app_names);

        // The overlay goes on the game's monitor: remember it whenever the game is in front.
        if let (Some(w), Some(pid)) = (fg_window, game_pid)
            && w.pid == pid
        {
            game_monitor = Some(w.monitor);
        }
        if game_pid.is_none() {
            game_monitor = None;
        }
        let exclusive = snapshot.frames.present_mode == Some(PresentMode::ExclusiveFullscreen)
            && matches!(snapshot.frames.state, CaptureState::Capturing | CaptureState::Paused);
        let mut overlay_settings = settings.overlay.clone();
        if let Some(preset) = profile.as_ref().and_then(|p| p.overlay_preset) {
            overlay_settings.preset = preset;
        }
        state.overlay.update(game_pid.is_some(), game_monitor, exclusive, &overlay_settings);
        snapshot.overlay = state.overlay.status(&settings.overlay.hotkey, state.hotkey.error());
        snapshot.overlay.widget_installed = state.widget.installed();
        // Drives: the list and free space change rarely; speeds every second; SSD temperatures every 2 s.
        if ticks.is_multiple_of(30) {
            drive_list = storage::drives();
            volumes = storage::volumes();
        }
        let rates = disk_counters.as_mut().and_then(PhysicalDisks::sample);
        if let Some(r) = &rates {
            for (n, rate) in r {
                if rate.read_bps + rate.write_bps > 0.0 {
                    drive_active.insert(*n, Instant::now());
                }
            }
        }
        if ticks.is_multiple_of(2) {
            for d in &drive_list {
                let awake =
                    d.spinning != Some(true) || drive_active.get(&d.number).is_some_and(|t| t.elapsed() < DRIVE_AWAKE);
                if awake {
                    match storage::temperature(d.number) {
                        Some(t) => drive_temps.insert(d.number, t),
                        None => drive_temps.remove(&d.number),
                    };
                }
            }
        }
        let drive_inputs: Vec<DriveInput> = drive_list
            .iter()
            .map(|d| {
                let t = drive_temps.get(&d.number);
                DriveInput {
                    number: d.number,
                    model: d.model.clone(),
                    bus: d.bus.to_owned(),
                    spinning: d.spinning,
                    temp_c: t.map(|t| t.temp_c),
                    warning_c: t.and_then(|t| t.warning_c),
                }
            })
            .collect();
        let volume_inputs: Vec<VolumeInput> = volumes
            .iter()
            .map(|v| VolumeInput {
                letter: v.letter,
                disk: v.disk,
                total_bytes: v.total_bytes,
                free_bytes: v.free_bytes,
            })
            .collect();
        snapshot.drives = drives::views(&drive_inputs, rates.as_ref(), &volume_inputs);

        state.sessions.tick(&snapshot, state.capture.take_worst_ms());
        snapshot.session = state.sessions.status(snapshot.frames.cap_fps, snapshot.frames.avg_fps);
        snapshot.apps = apps;
        snapshot.net = net;
        snapshot.update = state.updater.status();
        let fired = match state.alerts.lock() {
            Ok(mut engine) => {
                let fired = engine.tick(&snapshot, &settings.alerts, settings.temp_unit);
                snapshot.alerts = engine.recent();
                fired
            }
            Err(_) => Vec::new(),
        };
        for a in &fired {
            log::info!("alert: {} ({})", a.title, a.body);
            if settings.alerts.notify {
                use tauri_plugin_notification::NotificationExt;
                let _ = app.notification().builder().title(format!("FrameCulprit: {}", a.title)).body(&a.body).show();
            }
        }
        snapshot.tuning = state.tuning.status();
        snapshot.dlss = state.dlss.tick(&state.capture, &state.sessions);
        snapshot.clips =
            state.clips.status(&settings.clips, state.clip_save_hotkey.error().or(state.clip_record_hotkey.error()));
        emit(&app, TELEMETRY_EVENT, OVERLAY_TELEMETRY_EVENT, &snapshot);
        state.widget.publish(&snapshot, settings.temp_unit);
        state.clips.update(snapshot.game.as_ref(), &settings.clips);
        if let Ok(mut latest) = state.latest.lock() {
            *latest = Some(snapshot);
        }

        ticks += 1;
        thread::sleep(TICK.saturating_sub(tick.elapsed()));
    }
}

/// Sends an event to the views that are listening: the dashboard unless it sleeps, and the overlay while it
/// exists. The payload is serialized once for both.
fn emit<T: serde::Serialize>(app: &AppHandle, event: &str, overlay_event: &str, payload: &T) {
    let to_overlay = app.get_webview_window(overlay::LABEL).is_some();
    if !dashboard::awake() && !to_overlay {
        return;
    }
    let Ok(json) = serde_json::to_string(payload) else { return };
    if dashboard::awake() {
        let _ = app.emit_str(event, json.clone());
    }
    if to_overlay {
        let _ = app.emit_str(overlay_event, json);
    }
}

/// Feeds the detector the foreground window and the busiest GPU's load: a game on integrated graphics leaves the
/// graphics card idle.
fn detect_game<'a>(
    detector: &'a mut GameDetector,
    processes: &[ProcessInfo],
    feed: &SensorFeed,
    fg_window: Option<foreground::ForegroundWindow>,
) -> Option<&'a frameculprit_core::games::DetectedGame> {
    let by_pid: HashMap<u32, &ProcessInfo> = processes.iter().map(|p| (p.pid, p)).collect();
    let alive: HashSet<(u32, i64)> = processes.iter().map(|p| (p.pid, p.create_time)).collect();

    let fg = fg_window.and_then(|w| {
        let p = by_pid.get(&w.pid)?;
        Some(Foreground {
            pid: p.pid,
            create_time: p.create_time,
            exe: p.name.clone(),
            covers_monitor: w.covers_monitor,
        })
    });

    let gpu_load = feed.sample.as_ref().and_then(busiest_gpu_load);

    // An empty process list means the snapshot failed; don't drop the game because of that.
    detector.tick(fg.as_ref(), gpu_load, |pid, created| processes.is_empty() || alive.contains(&(pid, created)))
}

/// Replaces process-derived names with the app's own description ("Google Chrome"), looked up once per app.
/// Anti-cheat processes are never opened, not even to read their name.
fn name_apps(apps: &mut AppsView, cache: &mut HashMap<String, Option<String>>) {
    for row in &mut apps.rows {
        if row.protection == Some(Protection::AntiCheat) {
            continue;
        }
        if !cache.contains_key(&row.key) {
            // Only cache once the process could be read; it may have just exited.
            if let Some(path) = row.targets.first().and_then(|&(pid, created)| procinfo::image_path(pid, created)) {
                cache.insert(row.key.clone(), procinfo::file_description(&path));
            }
        }
        if let Some(Some(name)) = cache.get(&row.key) {
            row.name = name.clone();
        }
    }
}

/// Uses the apps' own descriptions where the apps table already looked them up.
fn name_net_apps(net: &mut NetView, cache: &HashMap<String, Option<String>>) {
    for a in &mut net.top {
        if let Some(Some(n)) = cache.get(&a.key) {
            a.name = n.clone();
        }
    }
    for h in &mut net.hogs {
        if let Some(Some(n)) = h.key.as_ref().and_then(|k| cache.get(k)) {
            h.name = n.clone();
        }
    }
}

/// `FRAMECULPRIT_RECORD=<file>` appends the bottleneck engine's input, one JSON line per second while a game runs.
/// The format matches the test fixtures in `crates/core/tests/fixtures/engine`.
fn recorder() -> Option<BufWriter<File>> {
    let path = std::env::var_os("FRAMECULPRIT_RECORD")?;
    let file = std::fs::OpenOptions::new().create(true).append(true).open(path).ok()?;
    Some(BufWriter::new(file))
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Used by the `get_snapshot` command so a freshly loaded UI doesn't wait a second for data.
pub fn latest(state: &AppState) -> Option<Snapshot> {
    state.latest.lock().ok().and_then(|l| l.clone())
}
