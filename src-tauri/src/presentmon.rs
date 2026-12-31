//! Runs Intel PresentMon against the detected game and turns its CSV stream into frame statistics.
//!
//! PresentMon reads the OS's ETW graphics events; it never touches the game process. It needs admin rights or
//! membership in "Performance Log Users", and says so on stderr when it has neither.

use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use frameculprit_core::activity::Resolution;
use frameculprit_core::dlss::{DlssMeasuring, DlssMode, DlssResult, Measurer};
use frameculprit_core::framegen::FrameSplitter;
use frameculprit_core::frames::{self, CaptureClock, Frame, FrameWindow, WINDOW_MS};
use frameculprit_core::model::{CaptureState, CauseCount, FrameBatch, FramesView, StutterMark};
use frameculprit_core::presentmon::{CsvSchema, PresentMonError, classify_stderr};
use frameculprit_core::session::{FrameHistogram, add_causes};
use frameculprit_core::stutter_match::{StutterMatcher, qpc_offset};
use frameculprit_core::timeline::StutterLog;

use crate::win::{etw, job, qpc};

/// Our own ETW session name, so we never collide with a PresentMon the user runs themselves.
pub const SESSION: &str = "FrameCulprit";
const EXE_NAME: &str = "presentmon.exe";
const DETACHED_PROCESS: u32 = 0x0000_0008;
/// No frames for this long while capturing means the game is minimised, loading or paused.
const PAUSED_AFTER: Duration = Duration::from_secs(3);
/// Upper bound on frames waiting for the UI, in case nobody drains them.
const MAX_PENDING: usize = 30_000;

struct Shared {
    target: Option<u32>,
    /// Bumped whenever the target changes or a retry is requested, so a running capture knows it's stale.
    generation: u64,
    state: CaptureState,
    message: Option<String>,
    window: FrameWindow,
    clock: CaptureClock,
    /// Puts generated frames together with the rendered ones they belong to, before anything counts them.
    splitter: FrameSplitter,
    /// The DLSS comparison's measurement in progress.
    measurer: Measurer,
    capture_id: u32,
    pending_frames: Vec<(f64, f32)>,
    pending_stutters: Vec<StutterMark>,
    /// Stutters waiting for their cause, and the causes matched in the last 60 seconds.
    matcher: StutterMatcher,
    /// QPC ms minus capture ms. Exact when PresentMon writes QPC times; otherwise estimated from arrival times.
    qpc_offset: Option<f64>,
    last_frame: Option<Instant>,
    stopped: bool,
    /// The whole session for this target, kept across PresentMon restarts, for the session report.
    session: SessionFrames,
}

/// Every frame and stutter of one game session.
#[derive(Default)]
pub struct SessionFrames {
    /// Frames the game rendered.
    pub frames: FrameHistogram,
    /// Frames on the screen that Frame Generation added to them.
    pub generated: u64,
    pub stutters: u32,
    pub causes: Vec<CauseCount>,
    /// Moments without a stutter that were checked the same way, and what was busy at them.
    pub ordinary_checks: u32,
    pub ordinary: Vec<CauseCount>,
    /// When each stutter was, for the report's timeline.
    pub stutter_log: StutterLog,
    /// The longest frame since it was last asked for.
    worst_ms: Option<f32>,
}

pub struct FrameCapture {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    child: Arc<Mutex<Option<Child>>>,
}

impl FrameCapture {
    pub fn start() -> Self {
        let shared = Arc::new((
            Mutex::new(Shared {
                target: None,
                generation: 0,
                state: CaptureState::NoGame,
                message: None,
                window: FrameWindow::default(),
                clock: CaptureClock::default(),
                splitter: FrameSplitter::default(),
                measurer: Measurer::default(),
                capture_id: 0,
                pending_frames: Vec::new(),
                pending_stutters: Vec::new(),
                matcher: StutterMatcher::default(),
                qpc_offset: None,
                last_frame: None,
                stopped: false,
                session: SessionFrames::default(),
            }),
            Condvar::new(),
        ));
        let child: Arc<Mutex<Option<Child>>> = Arc::default();

        // Clean up a session a previous FrameCulprit left behind if it crashed mid-capture.
        etw::stop_session(SESSION);

        let (s, c) = (shared.clone(), child.clone());
        thread::Builder::new()
            .name("presentmon-supervisor".into())
            .spawn(move || supervise(s, c))
            .expect("spawn presentmon supervisor");

        Self { shared, child }
    }

    /// Points capture at a game process, or stops it with `None`.
    pub fn set_target(&self, pid: Option<u32>) {
        let (lock, cvar) = &*self.shared;
        let Ok(mut s) = lock.lock() else { return };
        if s.target == pid {
            return;
        }
        s.target = pid;
        s.generation += 1;
        s.session = SessionFrames::default();
        s.state = if pid.is_some() { CaptureState::Starting } else { CaptureState::NoGame };
        s.message = None;
        drop(s);
        self.kill_child();
        cvar.notify_all();
    }

    /// Tries again after the user fixed permissions (e.g. relaunched as admin).
    pub fn retry(&self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut s) = lock.lock() {
            s.generation += 1;
        }
        self.kill_child();
        cvar.notify_all();
    }

    /// Stops capture and its ETW session now; called when FrameCulprit exits so nothing keeps tracing.
    pub fn shutdown(&self) {
        self.stop();
        etw::stop_session(SESSION);
    }

    pub fn stop(&self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut s) = lock.lock() {
            s.stopped = true;
            s.target = None;
            s.generation += 1;
        }
        self.kill_child();
        cvar.notify_all();
    }

    pub fn view(&self) -> FramesView {
        let (lock, _) = &*self.shared;
        let Ok(mut s) = lock.lock() else {
            return FramesView::empty(CaptureState::Unavailable, None);
        };
        let mut state = s.state;
        if state == CaptureState::Capturing && s.last_frame.is_some_and(|t| t.elapsed() > PAUSED_AFTER) {
            state = CaptureState::Paused;
        }
        let message = s.message.clone();
        let mode = s.window.present_mode();
        let stats = s.window.stats();
        let since = s.window.latest_t().unwrap_or(0.0) - WINDOW_MS;
        let causes = s.matcher.summary(since);
        frames::view(state, message, stats, mode, causes)
    }

    /// Starts measuring one mode of the DLSS comparison, after its countdown.
    pub fn measure(&self, mode: DlssMode) -> Result<(), String> {
        let mut s = self.shared.0.lock().map_err(|e| e.to_string())?;
        if s.target.is_none() {
            return Err("Start the game first: FrameCulprit measures its frames while you play.".into());
        }
        if matches!(s.state, CaptureState::NeedsPermission | CaptureState::Unavailable) {
            return Err(s.message.clone().unwrap_or_else(|| "Frame timing isn't available.".into()));
        }
        s.measurer.start(mode, now_ms());
        Ok(())
    }

    pub fn cancel_measure(&self) -> bool {
        self.shared.0.lock().is_ok_and(|mut s| s.measurer.cancel())
    }

    /// How far a measurement is, and what came of it once its time is up.
    pub fn tick_measure(&self) -> (Option<DlssMeasuring>, Option<Result<DlssResult, String>>) {
        let Ok(mut s) = self.shared.0.lock() else { return (None, None) };
        let now = now_ms();
        let done = s.measurer.finish(now);
        (s.measurer.status(now), done)
    }

    /// Everything captured for the current game so far, leaving an empty session behind. Call before changing
    /// the target, which would discard it.
    pub fn take_session(&self) -> SessionFrames {
        let Ok(mut s) = self.shared.0.lock() else { return SessionFrames::default() };
        let s = &mut *s;
        let to_unix = s.qpc_offset.unwrap_or(0.0) + now_ms() - qpc::now_ms();
        for mark in s.matcher.take_waiting() {
            s.session.stutter_log.push(mark.t_ms + to_unix, mark.ms, None);
        }
        std::mem::take(&mut s.session)
    }

    /// The longest frame since the last call, for the report's timeline.
    pub fn take_worst_ms(&self) -> Option<f32> {
        self.shared.0.lock().ok().and_then(|mut s| s.session.worst_ms.take())
    }

    /// Frames and stutters that arrived since the last call, for the graph. Stutters are held back until
    /// `explain` can say what caused them (about a second), so their chips arrive with a cause.
    pub fn take_batch(&self, explain: impl Fn(f64) -> Resolution) -> Option<FrameBatch> {
        let (lock, _) = &*self.shared;
        let mut s = lock.lock().ok()?;
        let s = &mut *s;
        let to_unix = s.qpc_offset.unwrap_or(0.0) + now_ms() - qpc::now_ms();
        for mark in s.matcher.resolve(qpc::now_ms(), &explain) {
            s.session.stutter_log.push(mark.t_ms + to_unix, mark.ms, mark.cause.as_ref());
            if let Some(c) = &mark.cause {
                add_causes(&mut s.session.causes, &[CauseCount { kind: c.kind, process: c.process.clone(), count: 1 }]);
            }
            s.pending_stutters.push(mark);
        }
        // Only while the game draws: with it minimised, whatever else runs isn't what's usual while playing.
        if s.last_frame.is_some_and(|f| f.elapsed() < Duration::from_secs(1))
            && let Some(c) = s.matcher.ordinary(qpc::now_ms(), &explain)
        {
            s.session.ordinary_checks += 1;
            if c.process.is_some() {
                add_causes(&mut s.session.ordinary, &[CauseCount { kind: c.kind, process: c.process, count: 1 }]);
            }
        }
        let since = s.window.latest_t().unwrap_or(0.0) - WINDOW_MS;
        s.matcher.prune(since);

        if s.pending_frames.is_empty() && s.pending_stutters.is_empty() {
            return None;
        }
        Some(FrameBatch {
            capture_id: s.capture_id,
            frames: std::mem::take(&mut s.pending_frames),
            stutters: std::mem::take(&mut s.pending_stutters),
        })
    }

    fn kill_child(&self) {
        if let Ok(mut guard) = self.child.lock()
            && let Some(c) = guard.as_mut()
        {
            let _ = c.kill();
        }
    }
}

/// Unix time in milliseconds.
fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

fn exe_path() -> Option<PathBuf> {
    // Tauri places external binaries next to the app executable.
    Some(std::env::current_exe().ok()?.parent()?.join(EXE_NAME))
}

fn set(shared: &(Mutex<Shared>, Condvar), generation: u64, state: CaptureState, message: Option<&str>) {
    if let Ok(mut s) = shared.0.lock() {
        // Ignore updates from a capture that has already been superseded.
        if s.generation == generation {
            s.state = state;
            s.message = message.map(str::to_owned);
        }
    }
}

/// Blocks until the generation moves on (new target, retry or stop).
fn wait_for_change(shared: &(Mutex<Shared>, Condvar), generation: u64, timeout: Option<Duration>) {
    let (lock, cvar) = shared;
    let Ok(guard) = lock.lock() else { return };
    match timeout {
        Some(t) => drop(cvar.wait_timeout_while(guard, t, |s| s.generation == generation && !s.stopped)),
        None => drop(cvar.wait_while(guard, |s| s.generation == generation && !s.stopped)),
    }
}

fn supervise(shared: Arc<(Mutex<Shared>, Condvar)>, child_slot: Arc<Mutex<Option<Child>>>) {
    loop {
        // Wait for a game.
        let (pid, generation) = {
            let (lock, cvar) = &*shared;
            let Ok(guard) = lock.lock() else { return };
            let Ok(s) = cvar.wait_while(guard, |s| s.target.is_none() && !s.stopped) else { return };
            if s.stopped {
                return;
            }
            (s.target.unwrap_or_default(), s.generation)
        };

        let Some(path) = exe_path().filter(|p| p.exists()) else {
            set(
                &shared,
                generation,
                CaptureState::Unavailable,
                Some("PresentMon (presentmon.exe) is missing. Reinstall FrameCulprit to restore frame timing."),
            );
            wait_for_change(&shared, generation, None);
            continue;
        };

        let outcome = run_capture(&shared, &child_slot, &path, pid, generation);
        etw::stop_session(SESSION);

        match outcome {
            Outcome::Superseded => continue,
            Outcome::AccessDenied => {
                set(
                    &shared,
                    generation,
                    CaptureState::NeedsPermission,
                    Some("Frame timing needs admin rights or one-time permission (Performance Log Users)."),
                );
                wait_for_change(&shared, generation, None);
            }
            Outcome::Failed(msg) => {
                set(&shared, generation, CaptureState::Unavailable, Some(&msg));
                // The game may simply have exited; the collector will clear the target. Otherwise retry.
                wait_for_change(&shared, generation, Some(Duration::from_secs(5)));
            }
        }
    }
}

enum Outcome {
    Superseded,
    AccessDenied,
    Failed(String),
}

fn run_capture(
    shared: &Arc<(Mutex<Shared>, Condvar)>,
    child_slot: &Arc<Mutex<Option<Child>>>,
    path: &PathBuf,
    pid: u32,
    generation: u64,
) -> Outcome {
    let pid_arg = pid.to_string();
    let spawned = Command::new(path)
        .args([
            "--process_id",
            &pid_arg,
            "--output_stdout",
            "--no_console_stats",
            "--session_name",
            SESSION,
            "--stop_existing_session",
            "--terminate_on_proc_exit",
            "--no_track_input",
            // Timestamps on the QPC clock, so stutters line up with FrameCulprit's activity samples.
            "--qpc_time_ms",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(DETACHED_PROCESS)
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => return Outcome::Failed(format!("PresentMon couldn't start: {e}")),
    };
    job::adopt(&child);

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    if let Ok(mut slot) = child_slot.lock() {
        *slot = Some(child);
    }
    if let Ok(mut s) = shared.0.lock() {
        if s.generation != generation {
            return Outcome::Superseded;
        }
        s.capture_id = s.capture_id.wrapping_add(1);
        s.window.clear();
        s.clock.clear();
        s.splitter.clear();
        s.pending_frames.clear();
        s.pending_stutters.clear();
        s.matcher.clear();
        s.qpc_offset = None;
        s.last_frame = None;
        s.state = CaptureState::Starting;
        s.message = None;
    }

    // Collect stderr on the side; it only matters if PresentMon exits.
    let stderr_text = Arc::new(Mutex::new(String::new()));
    let stderr_reader = stderr.map(|mut e| {
        let text = stderr_text.clone();
        thread::spawn(move || {
            let mut buf = String::new();
            let _ = e.read_to_string(&mut buf);
            if let Ok(mut t) = text.lock() {
                *t = buf;
            }
        })
    });

    if let Some(stdout) = stdout {
        let mut schema: Option<CsvSchema> = None;
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let Some(schema) = schema.as_ref() else {
                schema = CsvSchema::from_header(&line);
                continue;
            };
            let Some(record) = schema.parse(&line) else { continue };
            if record.pid != pid {
                continue;
            }
            let Ok(mut s) = shared.0.lock() else { break };
            if s.generation != generation {
                break;
            }
            s.last_frame = Some(Instant::now());
            s.state = CaptureState::Capturing;
            let t_ms = s.clock.settle(record.time_ms, record.frame_ms);
            let offset = match s.qpc_offset {
                // A row whose own timestamp was no good can't say how the two clocks relate either.
                Some(known) if t_ms != record.time_ms => known,
                known => qpc_offset(record.qpc_ms, record.time_ms, qpc::now_ms(), known),
            };
            s.qpc_offset = Some(offset);
            let split = s.splitter.push(Frame { t_ms, ..Frame::from(&record) });
            if split.switched {
                // The lows and stutters of mixed frames mean nothing next to those of rendered ones.
                log::info!(
                    "frames: generated frames {}",
                    if s.splitter.active() { "noticed" } else { "no longer seen" }
                );
                s.window.clear();
                s.matcher.clear();
            }
            // A generated frame is counted with the rendered one it belongs to.
            let Some(frame) = split.frame else { continue };
            s.measurer.on_frame(&frame, now_ms());
            s.session.frames.push(frame.ms);
            s.session.worst_ms = Some(s.session.worst_ms.map_or(frame.ms, |w| w.max(frame.ms)));
            s.session.generated += frame.shown.max(1) as u64 - 1;
            let started = s.window.push(frame, record.present_mode);
            if started.is_some() {
                s.session.stutters += 1;
            }
            let last = s.window.stutters().next_back().copied();
            s.matcher.on_frame(started, last, offset);
            s.pending_frames.push((frame.t_ms, frame.ms));
            if s.pending_frames.len() > MAX_PENDING {
                let excess = s.pending_frames.len() - MAX_PENDING;
                s.pending_frames.drain(..excess);
            }
        }
    }

    // PresentMon exited, was killed, or its output ended.
    let status = child_slot.lock().ok().and_then(|mut slot| slot.take()).and_then(|mut c| {
        let _ = c.kill();
        c.wait().ok()
    });
    if let Some(h) = stderr_reader {
        let _ = h.join();
    }

    if shared.0.lock().map(|s| s.generation != generation || s.stopped).unwrap_or(true) {
        return Outcome::Superseded;
    }
    let stderr = stderr_text.lock().map(|t| t.clone()).unwrap_or_default();
    match classify_stderr(&stderr) {
        Some(PresentMonError::AccessDenied) => Outcome::AccessDenied,
        _ => {
            let code = status.and_then(|s| s.code()).map_or_else(|| "unknown".into(), |c| c.to_string());
            Outcome::Failed(format!("PresentMon stopped (exit code {code}). Retrying…"))
        }
    }
}
