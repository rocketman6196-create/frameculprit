//! The snapshot the UI renders, emitted about once per second.
//! TypeScript bindings are generated into `src/bindings/` by `pnpm bindings`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::games::GameSource;
use crate::presentmon::PresentMode;

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Snapshot {
    /// Unix time in milliseconds.
    pub t_ms: f64,
    pub env: EnvInfo,
    /// The game being played, if one is detected.
    pub game: Option<GameView>,
    pub frames: FramesView,
    pub cpu: CpuView,
    /// `None` until the sensor sidecar has reported a GPU.
    pub gpu: Option<GpuView>,
    pub ram: RamView,
    pub footprint: Footprint,
    /// What's limiting the frame rate, from the bottleneck engine.
    pub verdict: Verdict,
    /// Other apps running alongside the game.
    pub apps: AppsView,
    pub net: NetView,
    pub overlay: OverlayStatus,
    pub session: SessionStatus,
    /// Physical drives, in disk order.
    pub drives: Vec<DriveView>,
    /// New versions: checking, downloading, ready to install.
    pub update: crate::update::UpdateStatus,
    /// Alerts to flash in the overlay now, newest first.
    pub alerts: Vec<crate::alerts::Alert>,
    pub clips: crate::clips::ClipStatus,
    pub tuning: crate::tuning::TuningStatus,
    /// FPS without DLSS, with it, and with Frame Generation, as measured for this game.
    pub dlss: crate::dlss::DlssStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DriveView {
    /// Windows' disk number (Disk Management shows the same).
    pub number: u32,
    /// Model, e.g. "ADATA LEGEND 860".
    pub name: String,
    /// "NVMe SSD", "SATA hard drive", "USB drive".
    pub kind: String,
    /// Drive letters on it, e.g. ["C:", "D:"].
    pub letters: Vec<String>,
    /// `None` when the drive doesn't report a temperature to Windows.
    pub temp_c: Option<f32>,
    pub temp_status: Option<Status>,
    /// Where it counts as Hot.
    pub hot_c: f32,
    pub read_mb_s: Option<f32>,
    pub write_mb_s: Option<f32>,
    /// Share of time the drive was busy.
    pub active_pct: Option<f32>,
    /// Across its drive letters.
    pub used_gb: Option<f32>,
    pub total_gb: Option<f32>,
}

/// A Windows power plan a profile can switch to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PowerPlan {
    /// Lowercase GUID without braces.
    pub guid: String,
    pub name: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionStatus {
    /// The profile in use: the game's own, "Default", or `None` when neither exists.
    pub profile: Option<String>,
    /// What the profile did when the game started ("Closed Spotify", "Power plan: High performance").
    pub actions: Vec<String>,
    /// Set when the game doesn't stick to the FPS cap the profile plans.
    pub cap_reminder: Option<String>,
    /// The report of the session that ended most recently while FrameCulprit was running.
    pub last_report: Option<crate::session::SessionReport>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OverlayStatus {
    pub visible: bool,
    /// The game runs in exclusive fullscreen, where no window can appear on top of it.
    pub blocked_by_exclusive: bool,
    /// The hotkey as registered, e.g. "Alt+F".
    pub hotkey: String,
    /// Why the hotkey couldn't be registered (usually another app already uses it).
    pub hotkey_message: Option<String>,
    /// The layout in use: the game's profile can override the one from Settings.
    pub preset: Option<crate::settings::OverlayPreset>,
    /// The FrameCulprit widget for Xbox Game Bar is installed (it shows over exclusive fullscreen too).
    pub widget_installed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PingState {
    /// No server chosen: FrameCulprit sends nothing.
    #[default]
    Off,
    /// Looking up the server's address.
    Resolving,
    Running,
    /// The server couldn't be found or reached; `message` says why.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PingView {
    pub state: PingState,
    pub message: Option<String>,
    /// Average of the last 10 replies.
    pub ping_ms: Option<f32>,
    /// Average change between consecutive replies.
    pub jitter_ms: Option<f32>,
    /// Share of the last 60 probes without a reply.
    pub loss_pct: Option<f32>,
    pub status: Option<Status>,
    /// The last 60 probes, oldest first; `null` is a lost one.
    pub recent_ms: Vec<Option<f32>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NetApp {
    /// Lowercase process name, the same key as the background apps table.
    pub key: String,
    pub name: String,
    pub down_mbps: f32,
    pub up_mbps: f32,
}

/// An app moving enough data to hurt the game.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NetHog {
    /// `None` when FrameCulprit can't tell which app it is (no per-app data).
    pub key: Option<String>,
    pub name: String,
    pub uploading: bool,
    pub mbps: f32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NetView {
    pub ping: PingView,
    /// Total across physical adapters, averaged over 3 s.
    pub down_mbps: Option<f32>,
    pub up_mbps: Option<f32>,
    /// Per-app bandwidth is available (it needs admin or "Performance Log Users").
    pub per_app: bool,
    /// Why per-app bandwidth isn't available.
    pub per_app_message: Option<String>,
    /// Apps using the network most, averaged over 5 s.
    pub top: Vec<NetApp>,
    pub hogs: Vec<NetHog>,
    /// The game's own traffic, when per-app data is available.
    pub game_mbps: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Impact {
    Low,
    Medium,
    High,
}

/// Why FrameCulprit won't close an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Protection {
    /// Closing anti-cheat ends the match or gets the game kicked. Always protected.
    AntiCheat,
    /// The game's launcher (or any launcher while a game runs); closing it can close the game.
    Launcher,
    Chat,
    Antivirus,
    Audio,
    /// Added to the protected list by the user.
    Listed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AppAction {
    Close,
    /// For sync clients while a game runs: close now, reopen automatically when the game exits.
    CloseUntilGameEnds,
    Protected,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppRow {
    /// Lowercase process name; identifies the app in commands.
    pub key: String,
    /// The app's own description ("Google Chrome"), or a name derived from the process name.
    pub name: String,
    pub exe: String,
    pub processes: u32,
    /// Share of total CPU capacity, averaged over the last 10 s (same scale as Task Manager).
    pub cpu_pct: f32,
    /// Busiest GPU engine use, averaged over the last 10 s. `None` when per-app GPU counters aren't available.
    pub gpu_pct: Option<f32>,
    pub ram_mb: f32,
    pub impact: Impact,
    /// One line on what drives the impact, for the tooltip.
    pub reason: String,
    pub action: AppAction,
    pub protection: Option<Protection>,
    /// Included in "Close all safe": not protected, impact Medium or High, and not an app where closing could
    /// lose unsaved work (editors, office apps, recorders).
    pub bulk_safe: bool,
    /// Processes to close, as (pid, creation time) so a reused PID is never hit.
    #[serde(skip)]
    #[ts(skip)]
    pub targets: Vec<(u32, i64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CloseMode {
    /// Ask the app to exit the way Windows does at sign-out.
    Close,
    /// Close, and reopen it when the game exits (sync clients).
    UntilGameEnds,
    /// Terminate it. Only offered after a normal close failed.
    Force,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CloseOutcome {
    pub key: String,
    pub name: String,
    pub ok: bool,
    /// Why it failed, in plain English.
    pub message: Option<String>,
    /// A normal close failed in a way that forcing it could fix.
    pub can_force: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppsView {
    /// Busiest apps first; quiet ones are left out.
    pub rows: Vec<AppRow>,
    /// Background apps running, including the quiet ones.
    pub total: u32,
    pub game_running: bool,
    /// Apps closed with "Close until game ends", waiting to be reopened.
    pub closed_until_game_ends: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EnvInfo {
    pub is_admin: bool,
    pub pawn_io_installed: bool,
    pub pawn_io_version: Option<String>,
    /// The user turned off the kernel driver in settings.
    pub driver_disabled: bool,
    pub sensors: SensorsState,
    /// Why the sensor sidecar is not running, in plain English.
    pub sensors_message: Option<String>,
    /// Frame capture is permitted: FrameCulprit is elevated or the user is in "Performance Log Users".
    pub frame_capture_allowed: bool,
    /// The user was added to "Performance Log Users" but hasn't signed out and back in yet.
    pub perf_log_users_pending: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GameView {
    pub name: String,
    pub exe: String,
    pub pid: u32,
    /// Unix time in milliseconds when FrameCulprit first saw the game.
    pub detected_at_ms: f64,
    pub source: GameSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CaptureState {
    NoGame,
    /// PresentMon is starting.
    Starting,
    Capturing,
    /// Capturing, but the game hasn't drawn a frame for a few seconds (minimised or loading).
    Paused,
    /// Needs admin or membership in "Performance Log Users".
    NeedsPermission,
    /// PresentMon is missing or keeps failing; `message` says why.
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FramesView {
    pub state: CaptureState,
    pub message: Option<String>,
    /// Frames on the screen a second, generated ones included.
    pub avg_fps: Option<f32>,
    /// With Frame Generation noticed: how many of them the game rendered...
    pub rendered_fps: Option<f32>,
    /// ...and how many were generated.
    pub generated_fps: Option<f32>,
    /// With Frame Generation noticed: frames sent a second that never reached the screen. Not part of `avg_fps`.
    pub hidden_fps: Option<f32>,
    /// Time of a rendered frame, like the lows and stutters below.
    pub frame_time_ms: Option<f32>,
    pub low1_fps: Option<f32>,
    pub low01_fps: Option<f32>,
    /// The 0.1% low is far enough below the average that the hitches are noticeable.
    pub low01_warn: bool,
    /// Detected frame-rate cap (limiter or V-Sync).
    pub cap_fps: Option<f32>,
    pub present_mode: Option<PresentMode>,
    /// Stutter spikes in the last 60 s.
    pub stutters: u32,
    /// Stutter spikes in the last 10 s, the bottleneck engine's window.
    pub recent_stutters: u32,
    /// Causes of the last 60 s of stutters that have been matched so far, most common first.
    pub stutter_causes: Vec<CauseCount>,
    /// GPU busy time as a share of frame time; near 100% means the GPU sets the frame rate.
    pub gpu_busy_pct: Option<f32>,
    /// CPU busy time as a share of frame time; near 100% means the game's CPU work sets the frame rate.
    pub cpu_busy_pct: Option<f32>,
}

impl FramesView {
    pub fn empty(state: CaptureState, message: Option<String>) -> Self {
        Self {
            state,
            message,
            avg_fps: None,
            rendered_fps: None,
            generated_fps: None,
            hidden_fps: None,
            frame_time_ms: None,
            low1_fps: None,
            low01_fps: None,
            low01_warn: false,
            cap_fps: None,
            present_mode: None,
            stutters: 0,
            recent_stutters: 0,
            stutter_causes: Vec::new(),
            gpu_busy_pct: None,
            cpu_busy_pct: None,
        }
    }
}

/// New frames since the previous batch, for the frame-time graph. Sent about 4 times a second while capturing.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FrameBatch {
    /// Changes whenever a new PresentMon capture starts; times restart from zero with each capture.
    pub capture_id: u32,
    /// `[time_ms, frame_time_ms]` pairs in the capture's timebase.
    pub frames: Vec<(f64, f32)>,
    pub stutters: Vec<StutterMark>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StutterMark {
    pub t_ms: f64,
    pub ms: f32,
    pub median_ms: f32,
    /// What happened on the PC within ±500 ms of the spike. `None` when FrameCulprit had no activity samples for
    /// that moment, so it couldn't check; `Unknown` when it checked and nothing stood out.
    pub cause: Option<StutterCause>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CauseKind {
    /// A background process that was idle started using a lot of CPU.
    BackgroundApp,
    /// Total CPU use jumped; `process` names the biggest contributor.
    CpuSpike,
    /// A burst of disk reads or writes; `process` names the busiest process, which may be the game.
    DiskIo,
    /// A burst of network traffic (per-app attribution comes with the network panel).
    Network,
    /// The game itself suddenly used much more CPU, the pattern of shader compilation. Always only "possible".
    ShaderCompile,
    /// Nothing on the PC stood out, and most of the extra time was the GPU's work on the frame. Says where the time
    /// went, not why.
    GpuFrame,
    /// Nothing on the PC stood out, and most of the extra time went by before the game handed the frame over.
    GameFrame,
    /// Nothing stood out in the ±500 ms around the spike, nor in the frame itself.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StutterCause {
    pub kind: CauseKind,
    pub process: Option<String>,
    /// One plain-English line with the numbers behind the match, for the tooltip.
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CauseCount {
    pub kind: CauseKind,
    pub process: Option<String>,
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum VerdictState {
    NoGame,
    /// A game is running but the 10-second window isn't full yet.
    Collecting,
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum VerdictKind {
    GpuBound,
    CpuBound,
    Capped,
    Throttling,
    VramFull,
    RamPressure,
    /// Nothing is maxed out and no cap was found.
    Unclear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Confidence {
    Low,
    Medium,
    High,
}

/// One check behind a verdict, shown under "Why?".
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Evidence {
    pub label: String,
    /// The measured value, formatted ("97%").
    pub value: String,
    /// What the rule looks for ("≥ 95%").
    pub rule: String,
    pub met: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Verdict {
    pub state: VerdictState,
    pub kind: Option<VerdictKind>,
    /// "GPU-bound · healthy".
    pub headline: String,
    /// Normal for healthy limits, Warm or Hot for problems worth fixing.
    pub status: Status,
    pub confidence: Option<Confidence>,
    /// 2–3 sentences with the numbers that led here.
    pub explanation: String,
    /// One concrete thing to try, if there is one.
    pub suggestion: Option<String>,
    pub evidence: Vec<Evidence>,
    /// Other findings that didn't make the headline ("VRAM is 96% full").
    pub also: Vec<String>,
    /// Seconds of the window filled (while collecting) or that agreed with the verdict (when ready).
    pub seconds: u32,
    pub window_seconds: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SensorsState {
    Starting,
    Running,
    Restarting,
    Unavailable,
}

/// A value that may be missing, with the reason it is missing so the UI can say what would fix it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Reading {
    pub value: Option<f32>,
    pub missing: Option<Missing>,
}

impl Reading {
    pub fn of(value: f32) -> Self {
        Self { value: Some(value), missing: None }
    }

    pub fn missing(reason: Missing) -> Self {
        Self { value: None, missing: Some(reason) }
    }

    /// A present value, or the given reason when there isn't one.
    pub fn or_missing(value: Option<f32>, reason: Missing) -> Self {
        match value {
            Some(v) => Self::of(v),
            None => Self::missing(reason),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Missing {
    /// FrameCulprit is not elevated.
    NeedsAdmin,
    /// Elevated, but the PawnIO driver is not installed.
    NeedsPawnIo,
    /// The user turned the kernel driver off in settings.
    DriverDisabled,
    /// The sensor sidecar has not reported yet.
    SensorsStarting,
    /// The sensor sidecar is not running.
    SensorsUnavailable,
    /// This hardware does not expose the sensor.
    NotSupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Status {
    Normal,
    Warm,
    Hot,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CpuView {
    pub name: Option<String>,
    pub temp_c: Reading,
    pub temp_peak_c: Option<f32>,
    pub temp_status: Option<Status>,
    /// Temperature at which the CPU starts cutting its clocks.
    pub throttle_c: f32,
    /// `true` when read from the CPU itself, `false` when it is the typical value for the vendor.
    pub throttle_measured: bool,
    pub load_pct: Option<f32>,
    /// Load of the busiest logical core; a single maxed-out thread can bottleneck a game.
    pub max_core_load_pct: Option<f32>,
    /// Effective clock averaged across cores, the same figure Task Manager shows as "Speed".
    pub clock_mhz: Option<f32>,
    pub power_w: Reading,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GpuView {
    pub name: String,
    pub vendor: String,
    /// The graphics card that sits idle while this GPU does the work: set when integrated graphics are shown
    /// on a PC that also has a card.
    pub idle_card: Option<String>,
    pub temp_c: Reading,
    pub temp_peak_c: Option<f32>,
    pub temp_status: Option<Status>,
    pub throttle_c: f32,
    pub load_pct: Reading,
    pub hotspot_c: Reading,
    pub hotspot_status: Option<Status>,
    pub vram_used_mb: Option<f32>,
    pub vram_total_mb: Option<f32>,
    pub clock_mhz: Option<f32>,
    pub power_w: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RamView {
    pub total_mb: f32,
    pub used_mb: f32,
    pub used_pct: f32,
    pub free_mb: f32,
    /// `None` while no game is detected.
    pub game_mb: Option<f32>,
    pub apps_mb: f32,
    /// Windows itself: system processes, services, drivers and the kernel.
    pub windows_mb: f32,
    pub kind: Option<String>,
    pub speed_mts: Option<u32>,
    pub modules: Option<u32>,
    pub channel_mode: Option<String>,
    pub channel_mode_inferred: bool,
    /// Data read back from disk because RAM ran short, in MB/s.
    pub paging_mb_s: Option<f32>,
    pub paging_active: bool,
    /// The background app using the most RAM (all its processes together), excluding the game and FrameCulprit.
    pub top_app: Option<AppUsage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppUsage {
    /// Process name, e.g. "chrome.exe".
    pub name: String,
    pub mb: f32,
    pub processes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Footprint {
    /// Share of total CPU capacity used by FrameCulprit and every process it started.
    pub cpu_pct: f32,
    /// Private working set of FrameCulprit and every process it started.
    pub ram_mb: f32,
    pub processes: u32,
}
