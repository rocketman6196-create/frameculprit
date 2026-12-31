//! The bottleneck engine (rules v1): what's limiting the frame rate, how sure we are, and what to try.
//!
//! It looks at a rolling 10-second window of once-a-second readings. A rule fires when its condition held for
//! at least 60% of the window; confidence comes from how consistently it held and whether a second signal
//! (PresentMon's per-frame GPU and CPU busy times) agrees. When several rules fire, problems (throttling,
//! VRAM, RAM) outrank limits (cap, CPU, GPU). A new verdict has to hold for 3 seconds before it replaces the
//! one on screen, so the card doesn't flicker between two close calls.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::model::{
    AppUsage, CaptureState, CauseCount, CauseKind, Confidence, Evidence, Snapshot, Status, Verdict, VerdictKind,
    VerdictState,
};

pub const WINDOW: usize = 10;
/// Seconds of data needed before the first verdict.
pub const MIN_SAMPLES: usize = 5;
/// Share of the window a rule's condition must hold for.
const FIRE_SHARE: f32 = 0.6;
/// Ticks a different verdict must win in a row before it replaces the shown one.
const SWITCH_TICKS: u32 = 3;

const GPU_BOUND_LOAD: f32 = 95.0;
const GPU_BOUND_MAX_CPU: f32 = 80.0;
const CPU_BOUND_MAX_GPU: f32 = 85.0;
const CPU_THREAD_MAXED: f32 = 90.0;
const BUSY_MAXED: f32 = 90.0;
const AT_CAP: f32 = 0.97;
const CAPPED_MAX_GPU: f32 = 90.0;
const CAPPED_MAX_CORE: f32 = 95.0;
const VRAM_FULL: f32 = 0.95;
const RAM_FULL_PCT: f32 = 90.0;
const CLOCK_DROP: f32 = 0.10;
/// Share of the window at or above the throttle point that counts as throttling.
const HOT_SHARE: f32 = 0.3;
/// Sustained load, for judging clock drops: GPU load, or the busiest CPU core.
const GPU_SUSTAINED: f32 = 90.0;
const CPU_SUSTAINED: f32 = 80.0;
/// Temperatures within this much of the throttle point make a clock drop "likely thermal".
const CPU_WARM_MARGIN: f32 = 15.0;
const GPU_WARM_MARGIN: f32 = 8.0;

/// The readings the engine uses, taken from one snapshot. Also the format of recorded sessions
/// (`FRAMECULPRIT_RECORD`) and of the test fixtures, one JSON object per line.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EngineInput {
    pub t_ms: f64,
    pub game: Option<String>,
    pub game_pid: Option<u32>,
    pub capturing: bool,
    /// The game is minimised or loading; the window doesn't advance.
    pub paused: bool,
    pub avg_fps: Option<f32>,
    pub cap_fps: Option<f32>,
    pub gpu_busy_pct: Option<f32>,
    pub cpu_busy_pct: Option<f32>,
    pub recent_stutters: u32,
    pub stutter_causes: Vec<CauseCount>,
    pub gpu_load: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub gpu_throttle_c: Option<f32>,
    pub gpu_clock_mhz: Option<f32>,
    pub vram_used_mb: Option<f32>,
    pub vram_total_mb: Option<f32>,
    pub cpu_load: Option<f32>,
    pub cpu_max_core: Option<f32>,
    pub cpu_temp: Option<f32>,
    pub cpu_throttle_c: f32,
    pub cpu_throttle_measured: bool,
    pub cpu_clock_mhz: Option<f32>,
    pub ram_used_pct: f32,
    pub paging_mb_s: Option<f32>,
    pub paging_active: bool,
    pub top_app: Option<AppUsage>,
}

impl EngineInput {
    pub fn from_snapshot(s: &Snapshot) -> Self {
        let gpu = s.gpu.as_ref();
        Self {
            t_ms: s.t_ms,
            game: s.game.as_ref().map(|g| g.name.clone()),
            game_pid: s.game.as_ref().map(|g| g.pid),
            capturing: s.frames.state == CaptureState::Capturing,
            paused: s.frames.state == CaptureState::Paused,
            avg_fps: s.frames.avg_fps,
            cap_fps: s.frames.cap_fps,
            gpu_busy_pct: s.frames.gpu_busy_pct,
            cpu_busy_pct: s.frames.cpu_busy_pct,
            recent_stutters: s.frames.recent_stutters,
            stutter_causes: s.frames.stutter_causes.clone(),
            gpu_load: gpu.and_then(|g| g.load_pct.value),
            gpu_temp: gpu.and_then(|g| g.temp_c.value),
            gpu_throttle_c: gpu.map(|g| g.throttle_c),
            gpu_clock_mhz: gpu.and_then(|g| g.clock_mhz),
            vram_used_mb: gpu.and_then(|g| g.vram_used_mb),
            vram_total_mb: gpu.and_then(|g| g.vram_total_mb),
            cpu_load: s.cpu.load_pct,
            cpu_max_core: s.cpu.max_core_load_pct,
            cpu_temp: s.cpu.temp_c.value,
            cpu_throttle_c: s.cpu.throttle_c,
            cpu_throttle_measured: s.cpu.throttle_measured,
            cpu_clock_mhz: s.cpu.clock_mhz,
            ram_used_pct: s.ram.used_pct,
            paging_mb_s: s.ram.paging_mb_s,
            paging_active: s.ram.paging_active,
            top_app: s.ram.top_app.clone(),
        }
    }

    fn at_cap(&self) -> bool {
        self.cap_fps.zip(self.avg_fps).is_some_and(|(cap, fps)| fps >= cap * AT_CAP)
    }

    fn vram_frac(&self) -> Option<f32> {
        self.vram_used_mb.zip(self.vram_total_mb.filter(|t| *t > 0.0)).map(|(u, t)| u / t)
    }

    fn gpu_bound(&self) -> bool {
        self.gpu_load.is_some_and(|g| g >= GPU_BOUND_LOAD) && self.cpu_load.is_some_and(|c| c < GPU_BOUND_MAX_CPU)
    }

    /// A thread near 100%: the busiest core, or PresentMon showing the game's CPU work fills the frame while
    /// the GPU waits. (Once-a-second core sampling can miss a thread that hops between cores; PresentMon can't.)
    fn cpu_thread_maxed(&self) -> bool {
        self.cpu_max_core.is_some_and(|c| c >= CPU_THREAD_MAXED)
            || self.cpu_busy_pct.is_some_and(|c| c >= BUSY_MAXED) && self.gpu_busy_pct.is_none_or(|g| g < 80.0)
    }

    fn cpu_bound(&self) -> bool {
        self.gpu_load.is_some_and(|g| g < CPU_BOUND_MAX_GPU) && !self.at_cap() && self.cpu_thread_maxed()
    }

    fn capped(&self) -> bool {
        self.at_cap()
            && self.gpu_load.is_some_and(|g| g < CAPPED_MAX_GPU)
            && self.cpu_max_core.is_none_or(|c| c < CAPPED_MAX_CORE)
    }

    fn ram_pressure(&self) -> bool {
        self.ram_used_pct > RAM_FULL_PCT || self.paging_active
    }

    fn cpu_hot(&self) -> bool {
        self.cpu_temp.is_some_and(|t| t >= self.cpu_throttle_c)
    }

    fn gpu_hot(&self) -> bool {
        self.gpu_temp.zip(self.gpu_throttle_c).is_some_and(|(t, limit)| t >= limit)
    }
}

impl Verdict {
    pub fn no_game() -> Self {
        Self {
            state: VerdictState::NoGame,
            kind: None,
            headline: "No game running".into(),
            status: Status::Normal,
            confidence: None,
            explanation: "Start a game and FrameCulprit works out what limits your frame rate.".into(),
            suggestion: None,
            evidence: Vec::new(),
            also: Vec::new(),
            seconds: 0,
            window_seconds: WINDOW as u32,
        }
    }

    fn collecting(seconds: usize) -> Self {
        Self {
            state: VerdictState::Collecting,
            headline: "Analysing…".into(),
            explanation: format!("Watching the game for {MIN_SAMPLES} seconds before giving a verdict."),
            seconds: seconds as u32,
            ..Self::no_game()
        }
    }
}

#[derive(Debug, Default)]
pub struct Engine {
    samples: VecDeque<EngineInput>,
    game_pid: Option<u32>,
    /// Highest window-median clocks seen under sustained load this session, the reference for clock drops.
    best_gpu_clock: Option<f32>,
    best_cpu_clock: Option<f32>,
    shown: Option<Verdict>,
    pending: Option<(VerdictKind, u32)>,
}

impl Engine {
    pub fn tick(&mut self, input: EngineInput) -> Verdict {
        if input.game_pid != self.game_pid {
            *self = Self { game_pid: input.game_pid, ..Self::default() };
        }
        if input.game_pid.is_none() {
            return Verdict::no_game();
        }
        if input.paused {
            return self.shown.clone().unwrap_or_else(|| Verdict::collecting(self.samples.len()));
        }

        self.samples.push_back(input);
        while self.samples.len() > WINDOW {
            self.samples.pop_front();
        }
        if self.samples.len() < MIN_SAMPLES {
            return Verdict::collecting(self.samples.len());
        }

        let w = Window::new(&self.samples);
        if let Some(c) = w.sustained_gpu_clock() {
            self.best_gpu_clock = Some(self.best_gpu_clock.map_or(c, |b| b.max(c)));
        }
        if let Some(c) = w.sustained_cpu_clock() {
            self.best_cpu_clock = Some(self.best_cpu_clock.map_or(c, |b| b.max(c)));
        }
        let next = evaluate(&w, self.best_gpu_clock, self.best_cpu_clock);
        self.settle(next)
    }

    /// Applies hysteresis: the first verdict shows at once, a different one only after winning 3 ticks in a row.
    fn settle(&mut self, next: Verdict) -> Verdict {
        let shown_kind = self.shown.as_ref().and_then(|v| v.kind);
        if shown_kind.is_none() || shown_kind == next.kind {
            self.pending = None;
            self.shown = Some(next);
        } else {
            let kind = next.kind.unwrap_or(VerdictKind::Unclear);
            let count = match self.pending {
                Some((k, n)) if k == kind => n + 1,
                _ => 1,
            };
            self.pending = Some((kind, count));
            if count >= SWITCH_TICKS {
                self.pending = None;
                self.shown = Some(next);
            }
        }
        self.shown.clone().unwrap_or_else(Verdict::no_game)
    }
}

struct Window<'a> {
    s: &'a VecDeque<EngineInput>,
}

impl<'a> Window<'a> {
    fn new(s: &'a VecDeque<EngineInput>) -> Self {
        Self { s }
    }

    fn n(&self) -> usize {
        self.s.len()
    }

    fn latest(&self) -> &EngineInput {
        self.s.back().expect("window is never empty")
    }

    fn count(&self, f: impl Fn(&EngineInput) -> bool) -> usize {
        self.s.iter().filter(|s| f(s)).count()
    }

    fn share(&self, f: impl Fn(&EngineInput) -> bool) -> f32 {
        self.count(f) as f32 / self.n() as f32
    }

    fn mean(&self, f: impl Fn(&EngineInput) -> Option<f32>) -> Option<f32> {
        let v: Vec<f32> = self.s.iter().filter_map(f).collect();
        (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
    }

    fn max(&self, f: impl Fn(&EngineInput) -> Option<f32>) -> Option<f32> {
        self.s.iter().filter_map(f).reduce(f32::max)
    }

    fn median(&self, f: impl Fn(&EngineInput) -> Option<f32>) -> Option<f32> {
        let mut v: Vec<f32> = self.s.iter().filter_map(f).collect();
        v.sort_by(f32::total_cmp);
        (!v.is_empty()).then(|| v[v.len() / 2])
    }

    /// Median GPU clock, if the GPU was busy the whole window.
    fn sustained_gpu_clock(&self) -> Option<f32> {
        let all_busy = self.s.iter().all(|s| s.gpu_load.is_some_and(|g| g >= GPU_SUSTAINED));
        if all_busy { self.median(|s| s.gpu_clock_mhz) } else { None }
    }

    fn sustained_cpu_clock(&self) -> Option<f32> {
        let all_busy = self.s.iter().all(|s| s.cpu_max_core.is_some_and(|c| c >= CPU_SUSTAINED));
        if all_busy { self.median(|s| s.cpu_clock_mhz) } else { None }
    }

    fn any_frames(&self) -> bool {
        self.s.iter().any(|s| s.capturing)
    }
}

fn pct(v: Option<f32>) -> String {
    v.map_or_else(|| "—".into(), |v| format!("{v:.0}%"))
}

fn held(n: usize, of: usize) -> Evidence {
    Evidence {
        label: "Held for".into(),
        value: format!("{n} of the last {of} s"),
        rule: "at least 60% of the window".into(),
        met: n as f32 >= of as f32 * FIRE_SHARE,
    }
}

fn ev(label: &str, value: String, rule: &str, met: bool) -> Evidence {
    Evidence { label: label.into(), value, rule: rule.into(), met }
}

fn from_share(share: f32) -> Confidence {
    if share >= 0.9 {
        Confidence::High
    } else if share >= 0.75 {
        Confidence::Medium
    } else {
        Confidence::Low
    }
}

fn lower(c: Confidence) -> Confidence {
    match c {
        Confidence::High => Confidence::Medium,
        _ => Confidence::Low,
    }
}

/// Rounds down to a tidy FPS cap suggestion a little under what the game reaches.
fn suggested_cap(fps: f32) -> u32 {
    (((fps * 0.9) / 5.0).floor() * 5.0).max(30.0) as u32
}

fn gb(mb: f32) -> String {
    format!("{:.1} GB", mb / 1024.0)
}

pub fn cause_label(kind: CauseKind) -> &'static str {
    match kind {
        CauseKind::BackgroundApp => "background app",
        CauseKind::CpuSpike => "CPU spike",
        CauseKind::DiskIo => "disk I/O",
        CauseKind::Network => "network burst",
        CauseKind::ShaderCompile => "possible shader compile",
        CauseKind::GpuFrame => "slow on the GPU",
        CauseKind::GameFrame => "slow in the game",
        CauseKind::Unknown => "unknown",
    }
}

fn stutter_summary(causes: &[CauseCount]) -> Option<String> {
    let total: u32 = causes.iter().map(|c| c.count).sum();
    if total == 0 {
        return None;
    }
    let parts: Vec<String> = causes
        .iter()
        .take(3)
        .map(|c| match &c.process {
            Some(p) => format!("{} {} ({p})", c.count, cause_label(c.kind)),
            None => format!("{} {}", c.count, cause_label(c.kind)),
        })
        .collect();
    let s = if total == 1 { "" } else { "s" };
    Some(format!("{total} stutter{s} in the last 60 s: {}.", parts.join(", ")))
}

/// Picks the verdict for a full-enough window.
fn evaluate(w: &Window, best_gpu_clock: Option<f32>, best_cpu_clock: Option<f32>) -> Verdict {
    let n = w.n();
    let latest = w.latest();
    let frames = w.any_frames();
    let mut also = Vec::new();

    // Throttling: at or over the throttle point for part of the window, or clocks >10% under their best.
    let gpu_hot = w.share(EngineInput::gpu_hot);
    let cpu_hot = w.share(EngineInput::cpu_hot);
    let gpu_drop = w.sustained_gpu_clock().zip(best_gpu_clock).map(|(c, b)| 1.0 - c / b);
    let cpu_drop = w.sustained_cpu_clock().zip(best_cpu_clock).map(|(c, b)| 1.0 - c / b);
    let throttling = gpu_hot >= HOT_SHARE
        || cpu_hot >= HOT_SHARE
        || gpu_drop.is_some_and(|d| d > CLOCK_DROP)
        || cpu_drop.is_some_and(|d| d > CLOCK_DROP);

    let vram_share = w.share(|s| s.vram_frac().is_some_and(|f| f > VRAM_FULL));
    let vram_full = vram_share >= FIRE_SHARE && latest.recent_stutters >= 1;
    let ram_share = w.share(EngineInput::ram_pressure);
    let ram_pressure = ram_share >= FIRE_SHARE;
    let capped = w.count(EngineInput::capped);
    let cpu_bound = w.count(EngineInput::cpu_bound);
    let gpu_bound = w.count(EngineInput::gpu_bound);

    if !frames {
        also.push("Frame timing is off, so this verdict uses load and temperatures only.".into());
    }
    if vram_share >= FIRE_SHARE && !vram_full {
        let f = w.max(EngineInput::vram_frac).unwrap_or(0.0);
        also.push(format!("VRAM is {:.0}% full, but it isn't causing stutters yet.", f * 100.0));
    }
    if let Some(s) = stutter_summary(&latest.stutter_causes) {
        also.push(s);
    }

    let mut v = if throttling {
        throttling_verdict(w, gpu_hot, cpu_hot, gpu_drop, cpu_drop)
    } else if vram_full {
        vram_verdict(w, vram_share)
    } else if ram_pressure {
        ram_verdict(w, ram_share)
    } else if capped as f32 >= n as f32 * FIRE_SHARE {
        capped_verdict(w, capped)
    } else if cpu_bound as f32 >= n as f32 * FIRE_SHARE {
        cpu_verdict(w, cpu_bound, frames)
    } else if gpu_bound as f32 >= n as f32 * FIRE_SHARE {
        gpu_verdict(w, gpu_bound, frames)
    } else {
        unclear_verdict(w)
    };

    // Problems that didn't make the headline still get a line.
    if v.kind != Some(VerdictKind::RamPressure) && ram_pressure {
        also.insert(0, format!("RAM is under pressure ({:.0}% used).", latest.ram_used_pct));
    }
    if v.kind != Some(VerdictKind::VramFull) && vram_full {
        also.insert(0, "VRAM is full and frames are spiking.".into());
    }
    v.also.extend(also);
    v
}

fn ready(kind: VerdictKind, headline: String, status: Status, confidence: Confidence) -> Verdict {
    Verdict {
        state: VerdictState::Ready,
        kind: Some(kind),
        headline,
        status,
        confidence: Some(confidence),
        window_seconds: WINDOW as u32,
        ..Verdict::no_game()
    }
}

fn throttling_verdict(w: &Window, gpu_hot: f32, cpu_hot: f32, gpu_drop: Option<f32>, cpu_drop: Option<f32>) -> Verdict {
    let l = w.latest();
    // Which part: the one at its throttle point, else the one whose clock dropped.
    let gpu = gpu_hot >= HOT_SHARE || (cpu_hot < HOT_SHARE && gpu_drop.is_some_and(|d| d > CLOCK_DROP));
    let (part, temp, limit, warm_margin, hot_share, drop, measured_limit) = if gpu {
        ("GPU", w.max(|s| s.gpu_temp), l.gpu_throttle_c, GPU_WARM_MARGIN, gpu_hot, gpu_drop, false)
    } else {
        (
            "CPU",
            w.max(|s| s.cpu_temp),
            Some(l.cpu_throttle_c),
            CPU_WARM_MARGIN,
            cpu_hot,
            cpu_drop,
            l.cpu_throttle_measured,
        )
    };
    let drop = drop.filter(|d| *d > 0.0);
    let at_limit = hot_share >= HOT_SHARE;
    let near_limit = temp.zip(limit).is_some_and(|(t, lim)| t >= lim - warm_margin);
    let thermal = at_limit || near_limit;

    let confidence = if at_limit && measured_limit && hot_share >= FIRE_SHARE {
        Confidence::High
    } else if at_limit || (near_limit && drop.is_some()) {
        Confidence::Medium
    } else {
        Confidence::Low
    };
    let headline = if thermal { format!("{part} thermal throttling") } else { format!("{part} clocks dropping") };
    let mut v = ready(VerdictKind::Throttling, headline, Status::Hot, confidence);

    let temp_text = match (temp, limit) {
        (Some(t), Some(lim)) => format!("The {part} reached {t:.0} °C against a throttle point of {lim:.0} °C"),
        _ => format!("The {part} temperature isn't available"),
    };
    let lost = match drop {
        Some(d) if d >= 0.02 => format!(
            "Its clock is {:.0}% below its best this session, so you're losing up to about {:.0}% performance.",
            d * 100.0,
            d * 100.0
        ),
        _ => "FrameCulprit hasn't seen it at full clocks yet this session, so it can't say how much performance is \
              lost."
            .into(),
    };
    v.explanation = if thermal {
        format!("{temp_text}, and it slows itself down to stay safe there. {lost}")
    } else {
        format!(
            "{temp_text}, which isn't hot enough to throttle, yet its clock fell under steady load. That usually \
             means a power limit rather than heat. {lost}"
        )
    };
    v.suggestion = Some(match (gpu, thermal) {
        (true, true) => "Improve airflow and clean the GPU's fans and heatsink. An FPS cap or a slightly lower power \
                         limit also cuts heat."
            .into(),
        (false, true) => "Check that the CPU cooler is seated well and its fan curve ramps up under load. An FPS cap \
                          also lowers CPU heat in games."
            .into(),
        _ => "Set Windows' power mode to Best performance and, on a laptop, plug in the charger.".into(),
    });

    v.evidence = vec![
        ev(
            "GPU temperature",
            w.max(|s| s.gpu_temp).map_or("—".into(), |t| format!("{t:.0} °C peak")),
            &l.gpu_throttle_c.map_or("at the throttle point".into(), |t| format!("≥ {t:.0} °C")),
            gpu_hot >= HOT_SHARE,
        ),
        ev(
            "CPU temperature",
            w.max(|s| s.cpu_temp).map_or("—".into(), |t| format!("{t:.0} °C peak")),
            &format!("≥ {:.0} °C{}", l.cpu_throttle_c, if l.cpu_throttle_measured { "" } else { " (typical)" }),
            cpu_hot >= HOT_SHARE,
        ),
        ev(
            "GPU clock vs best",
            gpu_drop.map_or("—".into(), |d| format!("{:.0}% lower", d.max(0.0) * 100.0)),
            "more than 10% lower under load",
            gpu_drop.is_some_and(|d| d > CLOCK_DROP),
        ),
        ev(
            "CPU clock vs best",
            cpu_drop.map_or("—".into(), |d| format!("{:.0}% lower", d.max(0.0) * 100.0)),
            "more than 10% lower under load",
            cpu_drop.is_some_and(|d| d > CLOCK_DROP),
        ),
    ];
    v.seconds = (hot_share * w.n() as f32).round() as u32;
    v
}

fn vram_verdict(w: &Window, share: f32) -> Verdict {
    let l = w.latest();
    let confidence = if share >= 0.9 && l.recent_stutters >= 3 { Confidence::High } else { Confidence::Medium };
    let mut v = ready(VerdictKind::VramFull, "VRAM full".into(), Status::Warm, confidence);
    let frac = w.max(EngineInput::vram_frac).unwrap_or(0.0);
    let s = if l.recent_stutters == 1 { "" } else { "s" };
    v.explanation = format!(
        "Video memory is {:.0}% full ({} of {}) and there were {} frame-time spike{s} in the last 10 s. When VRAM \
         runs out, textures spill into system RAM and frames hitch while they're fetched.",
        frac * 100.0,
        gb(l.vram_used_mb.unwrap_or(0.0)),
        gb(l.vram_total_mb.unwrap_or(0.0)),
        l.recent_stutters
    );
    v.suggestion = Some(
        "Lower texture quality (or the texture streaming budget) one step. It frees the most VRAM for the least \
         visible change."
            .into(),
    );
    let n = (share * w.n() as f32).round() as usize;
    v.evidence = vec![
        ev("VRAM used", format!("{:.0}%", frac * 100.0), "> 95%", true),
        ev("Stutters in the last 10 s", l.recent_stutters.to_string(), "at least 1", l.recent_stutters >= 1),
        held(n, w.n()),
    ];
    v.seconds = n as u32;
    v
}

fn ram_verdict(w: &Window, share: f32) -> Verdict {
    let l = w.latest();
    let paging = w.share(|s| s.paging_active);
    let confidence = if paging >= 0.5 { Confidence::High } else { Confidence::Medium };
    let mut v = ready(VerdictKind::RamPressure, "RAM pressure".into(), Status::Warm, confidence);
    let paging_text = match w.max(|s| s.paging_mb_s).filter(|_| paging > 0.0) {
        Some(mb) => format!(" and Windows is reading memory back from disk at up to {mb:.0} MB/s"),
        None => String::new(),
    };
    v.explanation = format!(
        "RAM is {:.0}% used{paging_text}. When memory runs short, Windows moves data to disk, and reading it back \
         causes hitches.",
        l.ram_used_pct
    );
    v.suggestion = Some(match &l.top_app {
        Some(app) => format!("Close {} (using {}) or other apps you don't need while playing.", app.name, gb(app.mb)),
        None => "Close apps you don't need while playing.".into(),
    });
    let n = (share * w.n() as f32).round() as usize;
    v.evidence = vec![
        ev("RAM used", format!("{:.0}%", l.ram_used_pct), "> 90%", l.ram_used_pct > RAM_FULL_PCT),
        ev(
            "Paging",
            if paging > 0.0 { format!("{:.0}% of the window", paging * 100.0) } else { "None".into() },
            "1 MB/s or more with RAM 85% used",
            paging > 0.0,
        ),
        ev(
            "Biggest background app",
            l.top_app.as_ref().map_or("—".into(), |a| format!("{} · {}", a.name, gb(a.mb))),
            "named so you can close it",
            l.top_app.is_some(),
        ),
        held(n, w.n()),
    ];
    v.seconds = n as u32;
    v
}

fn capped_verdict(w: &Window, n: usize) -> Verdict {
    let l = w.latest();
    let mut v =
        ready(VerdictKind::Capped, "FPS-capped · fine".into(), Status::Normal, from_share(n as f32 / w.n() as f32));
    let cap = l.cap_fps.or(w.median(|s| s.cap_fps)).unwrap_or(0.0);
    let gpu = w.mean(|s| s.gpu_load);
    let core = w.mean(|s| s.cpu_max_core);
    v.explanation = format!(
        "You're holding the {cap:.0} FPS cap with headroom on both the GPU ({} load) and the CPU (busiest core {}). \
         That's fine: a cap keeps frame times even and the PC cooler and quieter.",
        pct(gpu),
        pct(core)
    );
    v.suggestion = Some(format!(
        "Nothing to change. If your monitor refreshes faster than {cap:.0} Hz and you want more FPS, raise the cap."
    ));
    v.evidence = vec![
        ev(
            "FPS vs cap",
            format!("{:.0} of {cap:.0}", w.mean(|s| s.avg_fps).unwrap_or(0.0)),
            "within 3% of the cap",
            true,
        ),
        ev("GPU load", pct(gpu), "< 90%", gpu.is_some_and(|g| g < CAPPED_MAX_GPU)),
        ev("Busiest CPU core", pct(core), "< 95%", core.is_none_or(|c| c < CAPPED_MAX_CORE)),
        held(n, w.n()),
    ];
    v.seconds = n as u32;
    v
}

fn cpu_verdict(w: &Window, n: usize, frames: bool) -> Verdict {
    let gpu = w.mean(|s| s.gpu_load);
    let core = w.mean(|s| s.cpu_max_core);
    let cpu_busy = w.mean(|s| s.cpu_busy_pct);
    let fps = w.mean(|s| s.avg_fps);
    let cap = w.latest().cap_fps;

    let mut confidence = from_share(n as f32 / w.n() as f32);
    // Without PresentMon agreeing, the per-core reading alone can't be fully trusted.
    if cpu_busy.is_none_or(|c| c < 85.0) {
        confidence = confidence.min(Confidence::Medium);
    }
    if !frames {
        confidence = lower(confidence);
    }
    let mut v = ready(VerdictKind::CpuBound, "CPU-bound".into(), Status::Warm, confidence);

    let fps_text = match (cap, frames) {
        (Some(c), _) => format!("FPS is below the {c:.0} cap"),
        (None, true) => "there's no FPS cap".into(),
        (None, false) => "frame timing is off".into(),
    };
    let thread = match (core, cpu_busy) {
        (Some(c), _) if c >= CPU_THREAD_MAXED => format!("your busiest CPU core averages {c:.0}%"),
        (_, Some(b)) => format!("the game's CPU work fills {b:.0}% of every frame"),
        _ => "a CPU thread is maxed out".into(),
    };
    v.explanation = format!(
        "The GPU is only {} busy and {fps_text}, while {thread}. The game is waiting on the CPU, so lowering \
         graphics settings won't raise FPS much.",
        pct(gpu)
    );
    let cap_text = match fps {
        Some(f) => format!("Cap FPS at about {}", suggested_cap(f)),
        None => "Set an FPS cap a little below your usual FPS".into(),
    };
    v.suggestion = Some(format!(
        "{cap_text} for steadier frame times, close CPU-heavy background apps, and lower CPU-heavy settings such as \
         view distance, crowds and physics."
    ));
    v.evidence = vec![
        ev("GPU load", pct(gpu), "< 85%", gpu.is_some_and(|g| g < CPU_BOUND_MAX_GPU)),
        ev(
            "FPS vs cap",
            cap.map_or("No cap".into(), |c| format!("{:.0} of {c:.0}", fps.unwrap_or(0.0))),
            "below the cap",
            true,
        ),
        ev("Busiest CPU core", pct(core), "≥ 90%", core.is_some_and(|c| c >= CPU_THREAD_MAXED)),
        ev("CPU busy per frame", pct(cpu_busy), "≥ 90% (PresentMon)", cpu_busy.is_some_and(|c| c >= BUSY_MAXED)),
        held(n, w.n()),
    ];
    v.seconds = n as u32;
    v
}

fn gpu_verdict(w: &Window, n: usize, frames: bool) -> Verdict {
    let gpu = w.mean(|s| s.gpu_load);
    let cpu = w.mean(|s| s.cpu_load);
    let gpu_busy = w.mean(|s| s.gpu_busy_pct);
    let stutters = w.latest().recent_stutters;

    let mut confidence = from_share(n as f32 / w.n() as f32);
    if gpu_busy.is_some_and(|g| g < 80.0) {
        confidence = lower(confidence);
    }
    if !frames {
        confidence = lower(confidence);
    }
    let headline = if stutters >= 3 { "GPU-bound · stuttering" } else { "GPU-bound · healthy" };
    let mut v = ready(VerdictKind::GpuBound, headline.into(), Status::Normal, confidence);
    v.explanation = format!(
        "Your GPU is working at {} while the CPU averages {}, so the graphics card is setting your frame rate. \
         That's the healthy kind of limit: you're getting what the GPU can deliver.",
        pct(gpu),
        pct(cpu)
    );
    v.suggestion = Some(
        "For more FPS, lower the resolution scale (or turn on DLSS or FSR) or shadow quality. Those cost the GPU the \
         most."
            .into(),
    );
    v.evidence = vec![
        ev("GPU load", pct(gpu), "≥ 95%", gpu.is_some_and(|g| g >= GPU_BOUND_LOAD)),
        ev("CPU load", pct(cpu), "< 80%", cpu.is_some_and(|c| c < GPU_BOUND_MAX_CPU)),
        ev("GPU busy per frame", pct(gpu_busy), "≥ 90% (PresentMon)", gpu_busy.is_some_and(|g| g >= BUSY_MAXED)),
        ev("Throttling", "None".into(), "none", true),
        held(n, w.n()),
    ];
    v.seconds = n as u32;
    v
}

fn unclear_verdict(w: &Window) -> Verdict {
    let gpu = w.mean(|s| s.gpu_load);
    let core = w.mean(|s| s.cpu_max_core);
    let cap = w.latest().cap_fps;
    let mut v = ready(VerdictKind::Unclear, "No single bottleneck".into(), Status::Normal, Confidence::Low);
    v.explanation = match gpu {
        Some(g) => format!(
            "Neither the GPU ({g:.0}%) nor any CPU core ({}) is maxed out{}. The limit may be the game engine, a cap \
             FrameCulprit can't see (like V-Sync), or a game thread hopping between cores faster than once-a-second \
             sampling shows.",
            pct(core),
            if cap.is_some() { "" } else { ", and no FPS cap was found" }
        ),
        None => "GPU load isn't available yet, so FrameCulprit can't tell what limits the frame rate.".into(),
    };
    v.suggestion = Some("If FPS feels low, check the in-game FPS limit and V-Sync first.".into());
    v.evidence = vec![
        ev("GPU load", pct(gpu), "≥ 95% for GPU-bound", gpu.is_some_and(|g| g >= GPU_BOUND_LOAD)),
        ev("Busiest CPU core", pct(core), "≥ 90% for CPU-bound", core.is_some_and(|c| c >= CPU_THREAD_MAXED)),
        ev("FPS cap", cap.map_or("None found".into(), |c| format!("{c:.0}")), "held for capped", false),
    ];
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A GPU-bound second: GPU 98%, CPU 35%, busiest core 70%, 140 FPS, no cap.
    fn gpu_bound() -> EngineInput {
        EngineInput {
            game: Some("Apex Legends".into()),
            game_pid: Some(100),
            capturing: true,
            avg_fps: Some(140.0),
            gpu_busy_pct: Some(97.0),
            cpu_busy_pct: Some(60.0),
            gpu_load: Some(98.0),
            gpu_temp: Some(70.0),
            gpu_throttle_c: Some(83.0),
            gpu_clock_mhz: Some(1900.0),
            vram_used_mb: Some(6000.0),
            vram_total_mb: Some(12288.0),
            cpu_load: Some(35.0),
            cpu_max_core: Some(70.0),
            cpu_temp: Some(65.0),
            cpu_throttle_c: 100.0,
            cpu_throttle_measured: true,
            cpu_clock_mhz: Some(4500.0),
            ram_used_pct: 50.0,
            ..Default::default()
        }
    }

    fn cpu_bound() -> EngineInput {
        EngineInput {
            gpu_load: Some(60.0),
            gpu_busy_pct: Some(55.0),
            cpu_max_core: Some(97.0),
            cpu_busy_pct: Some(95.0),
            ..gpu_bound()
        }
    }

    fn run(engine: &mut Engine, s: &EngineInput, n: usize) -> Verdict {
        let mut v = Verdict::no_game();
        for i in 0..n {
            v = engine.tick(EngineInput { t_ms: i as f64 * 1000.0, ..s.clone() });
        }
        v
    }

    #[test]
    fn no_game_and_collecting() {
        let mut e = Engine::default();
        assert_eq!(e.tick(EngineInput::default()).state, VerdictState::NoGame);
        let v = run(&mut e, &gpu_bound(), 4);
        assert_eq!(v.state, VerdictState::Collecting);
        assert_eq!(v.seconds, 4);
        assert_eq!(run(&mut e, &gpu_bound(), 1).state, VerdictState::Ready, "the fifth second gives a verdict");
    }

    #[test]
    fn a_new_verdict_must_hold_three_seconds() {
        let mut e = Engine::default();
        assert_eq!(run(&mut e, &gpu_bound(), 10).kind, Some(VerdictKind::GpuBound));
        // Six CPU-bound seconds tip the window (60%), then it needs 3 ticks in a row to switch.
        let kinds: Vec<_> = (0..9).map(|_| e.tick(cpu_bound()).kind.unwrap()).collect();
        assert_eq!(kinds[..7], [VerdictKind::GpuBound; 7]);
        assert_eq!(kinds[7..], [VerdictKind::CpuBound; 2]);
    }

    #[test]
    fn a_new_game_starts_over() {
        let mut e = Engine::default();
        run(&mut e, &gpu_bound(), 10);
        let v = e.tick(EngineInput { game_pid: Some(200), ..gpu_bound() });
        assert_eq!(v.state, VerdictState::Collecting);
        assert_eq!(v.seconds, 1);
    }

    #[test]
    fn paused_seconds_do_not_count() {
        let mut e = Engine::default();
        run(&mut e, &gpu_bound(), 3);
        let v = run(&mut e, &EngineInput { paused: true, ..gpu_bound() }, 5);
        assert_eq!(v.state, VerdictState::Collecting);
        assert_eq!(v.seconds, 3);
    }

    #[test]
    fn suggested_cap_is_tidy() {
        assert_eq!(suggested_cap(143.0), 125);
        assert_eq!(suggested_cap(260.0), 230);
        assert_eq!(suggested_cap(20.0), 30);
    }

    /// Replays a recorded session (`tests/fixtures/engine`) and returns the final verdict.
    fn replay(ndjson: &str) -> Verdict {
        let mut e = Engine::default();
        let mut v = Verdict::no_game();
        for line in ndjson.lines().filter(|l| !l.trim().is_empty()) {
            v = e.tick(serde_json::from_str(line).expect("fixture line"));
        }
        v
    }

    macro_rules! fixture {
        ($name:literal) => {
            replay(include_str!(concat!("../tests/fixtures/engine/", $name, ".ndjson")))
        };
    }

    #[test]
    fn rule_gpu_bound() {
        let v = fixture!("gpu_bound");
        assert_eq!(v.kind, Some(VerdictKind::GpuBound));
        assert_eq!(v.headline, "GPU-bound · healthy");
        assert_eq!(v.confidence, Some(Confidence::High));
        assert_eq!(v.status, Status::Normal);
        assert!(v.evidence.iter().all(|e| e.met), "{:#?}", v.evidence);
        assert!(v.suggestion.unwrap().contains("resolution scale"));
    }

    #[test]
    fn rule_gpu_bound_with_stutters_names_their_causes() {
        let v = fixture!("gpu_bound_stuttering");
        assert_eq!(v.headline, "GPU-bound · stuttering");
        assert!(
            v.also.iter().any(|a| a == "4 stutters in the last 60 s: 3 disk I/O (steam.exe), 1 unknown."),
            "{:?}",
            v.also
        );
    }

    #[test]
    fn rule_cpu_bound() {
        let v = fixture!("cpu_bound");
        assert_eq!(v.kind, Some(VerdictKind::CpuBound));
        assert_eq!(v.confidence, Some(Confidence::High), "per-core load and PresentMon CPU busy agree");
        assert!(v.explanation.contains("there's no FPS cap"));
        let s = v.suggestion.unwrap();
        assert!(s.starts_with("Cap FPS at about 2"), "{s}");
    }

    #[test]
    fn rule_cpu_bound_without_frame_timing_is_less_sure() {
        let v = fixture!("cpu_bound_no_frames");
        assert_eq!(v.kind, Some(VerdictKind::CpuBound));
        assert_eq!(v.confidence, Some(Confidence::Low));
        assert!(v.also[0].contains("Frame timing is off"));
    }

    #[test]
    fn rule_fps_capped() {
        let v = fixture!("capped");
        assert_eq!(v.kind, Some(VerdictKind::Capped));
        assert_eq!(v.headline, "FPS-capped · fine");
        assert!(v.explanation.contains("240 FPS cap"));
        assert!(v.suggestion.unwrap().starts_with("Nothing to change"));
    }

    #[test]
    fn rule_thermal_throttling_shows_performance_lost() {
        let v = fixture!("gpu_thermal");
        assert_eq!(v.kind, Some(VerdictKind::Throttling));
        assert_eq!(v.headline, "GPU thermal throttling");
        assert_eq!(v.status, Status::Hot);
        assert_eq!(v.confidence, Some(Confidence::Medium), "83 °C is NVIDIA's typical target, not a measured one");
        assert!(v.explanation.contains("13% below its best"), "{}", v.explanation);
    }

    #[test]
    fn rule_clock_drop_without_heat_is_called_a_power_limit() {
        let v = fixture!("cpu_power_limit");
        assert_eq!(v.kind, Some(VerdictKind::Throttling));
        assert_eq!(v.headline, "CPU clocks dropping");
        assert_eq!(v.confidence, Some(Confidence::Low));
        assert!(v.explanation.contains("power limit"));
    }

    #[test]
    fn rule_vram_full() {
        let v = fixture!("vram_full");
        assert_eq!(v.kind, Some(VerdictKind::VramFull));
        assert_eq!(v.confidence, Some(Confidence::High));
        assert!(v.suggestion.unwrap().contains("texture"));
    }

    #[test]
    fn vram_nearly_full_without_spikes_is_only_a_note() {
        let mut e = Engine::default();
        let s = EngineInput { vram_used_mb: Some(11_900.0), ..gpu_bound() };
        let v = run(&mut e, &s, 10);
        assert_eq!(v.kind, Some(VerdictKind::GpuBound));
        assert!(v.also.iter().any(|a| a.contains("isn't causing stutters")));
    }

    #[test]
    fn rule_ram_pressure_names_the_biggest_app() {
        let v = fixture!("ram_pressure");
        assert_eq!(v.kind, Some(VerdictKind::RamPressure));
        assert_eq!(v.confidence, Some(Confidence::High), "paging confirms it");
        assert_eq!(
            v.suggestion.unwrap(),
            "Close chrome.exe (using 3.1 GB) or other apps you don't need while playing."
        );
    }

    #[test]
    fn file_loading_with_ram_to_spare_is_not_ram_pressure() {
        let v = fixture!("file_loading");
        assert_eq!(v.kind, Some(VerdictKind::GpuBound));
        assert!(v.also.iter().all(|a| !a.contains("RAM")), "{:?}", v.also);
    }

    #[test]
    fn nothing_maxed_out_is_unclear_and_low_confidence() {
        let v = fixture!("unclear");
        assert_eq!(v.kind, Some(VerdictKind::Unclear));
        assert_eq!(v.confidence, Some(Confidence::Low));
        assert!(v.explanation.contains("no FPS cap was found"));
    }

    #[test]
    fn problems_outrank_limits() {
        // GPU-bound and RAM pressure at once: RAM pressure is the headline.
        let mut e = Engine::default();
        let s = EngineInput { ram_used_pct: 95.0, ..gpu_bound() };
        assert_eq!(run(&mut e, &s, 10).kind, Some(VerdictKind::RamPressure));
        // Throttling outranks RAM pressure, which stays as a note.
        let mut e = Engine::default();
        let s = EngineInput { ram_used_pct: 95.0, gpu_temp: Some(85.0), ..gpu_bound() };
        let v = run(&mut e, &s, 10);
        assert_eq!(v.kind, Some(VerdictKind::Throttling));
        assert!(v.also[0].starts_with("RAM is under pressure"));
    }

    #[test]
    fn stutter_causes_are_summarised() {
        let c = |kind, p: Option<&str>, count| CauseCount { kind, process: p.map(str::to_owned), count };
        let s = stutter_summary(&[c(CauseKind::DiskIo, Some("steam.exe"), 2), c(CauseKind::Unknown, None, 1)]).unwrap();
        assert_eq!(s, "3 stutters in the last 60 s: 2 disk I/O (steam.exe), 1 unknown.");
        assert_eq!(stutter_summary(&[]), None);
    }
}
