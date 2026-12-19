//! Stutter causes: what else happened on the PC around each frame-time spike.
//!
//! The app samples every process's CPU time and I/O (one `NtQuerySystemInformation` call, no process handles),
//! total CPU, disk and network throughput every 250 ms while a game runs. Each stutter is compared with the
//! samples within ±500 ms of it and with the 4 s before that. The strongest burst wins; when nothing stands
//! out the cause is "unknown". A cause is never guessed, and shader compilation is only ever "possible".

use std::collections::{HashMap, HashSet, VecDeque};

use crate::footprint::ProcessInfo;
use crate::model::{CauseCount, CauseKind, StutterCause};

/// How often the app samples activity while a game runs.
pub const SAMPLE_MS: u64 = 250;
/// Events this close to a spike can explain it.
pub const MATCH_MS: f64 = 500.0;
/// "Usual" activity is measured over this long before the match window.
const BASELINE_MS: f64 = 4_000.0;
const KEEP_MS: f64 = 20_000.0;
const TOP_CPU: usize = 6;
const TOP_IO: usize = 3;
const MB: f64 = 1024.0 * 1024.0;

/// A background app "wakes up" when it reaches this share of one core...
const WAKE_CPU: f32 = 25.0;
/// ...and at least this multiple of its usual use plus 10 points.
const WAKE_RATIO: f32 = 3.0;
/// A process that starts during the window only needs this much.
const STARTED_CPU: f32 = 10.0;
/// Total CPU (share of all logical processors) must jump this many points.
const CPU_SPIKE_POINTS: f32 = 15.0;
/// Disk and network bursts must reach this many MB/s and four times the usual rate.
const DISK_MB_S: f32 = 15.0;
const NET_MB_S: f32 = 2.5;
/// The game must use at least this much more of a core (or 30% more) for a possible shader compile.
const SHADER_EXTRA_CPU: f32 = 50.0;

/// One process name's activity over one sample (all processes with that name added up).
#[derive(Debug, Clone, PartialEq)]
pub struct AppActivity {
    pub name: String,
    /// Share of one logical core, so 200 means two cores' worth.
    pub cpu: f32,
    pub io_mb_s: f32,
    /// A process with this name started during the sample.
    pub started: bool,
}

/// Activity over one sample interval `(t_ms - dt_ms, t_ms]`, on the QPC clock in ms.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivityTick {
    pub t_ms: f64,
    pub dt_ms: f64,
    pub total_cpu_pct: Option<f32>,
    pub game_cpu: Option<f32>,
    pub game_io_mb_s: f32,
    pub disk_mb_s: Option<f32>,
    pub net_mb_s: Option<f32>,
    /// The busiest apps by CPU and by I/O; anything not listed was quieter than all of them.
    pub apps: Vec<AppActivity>,
}

/// What the app read from Windows for one sample.
pub struct ActivityInput<'a> {
    pub t_ms: f64,
    pub processes: &'a [ProcessInfo],
    pub total_cpu_pct: Option<f32>,
    pub game_pid: Option<u32>,
    /// FrameCulprit's own processes, which are never a cause.
    pub own: &'a HashSet<u32>,
    pub disk_bytes_per_sec: Option<f64>,
    /// Cumulative bytes in and out across physical network adapters.
    pub net_bytes_total: Option<u64>,
}

/// Turns successive process snapshots into per-interval activity.
#[derive(Debug, Default)]
pub struct ActivityTracker {
    prev_t: Option<f64>,
    prev: HashMap<(u32, i64), (i64, u64)>,
    prev_net: Option<u64>,
}

impl ActivityTracker {
    /// Returns `None` for the first sample, which only sets the starting point.
    pub fn tick(&mut self, input: &ActivityInput) -> Option<ActivityTick> {
        let prev_t = self.prev_t.replace(input.t_ms);
        let net = input.net_bytes_total.and_then(|now| self.prev_net.replace(now).map(|p| now.saturating_sub(p)));
        if input.net_bytes_total.is_none() {
            self.prev_net = None;
        }

        let mut next = HashMap::with_capacity(input.processes.len());
        let first = self.prev.is_empty();
        let mut game_cpu = None;
        let mut game_io = 0f64;
        let mut apps: HashMap<String, AppActivity> = HashMap::new();
        let dt = prev_t.map(|p| input.t_ms - p).filter(|dt| *dt > 0.0);

        for p in input.processes {
            next.insert((p.pid, p.create_time), (p.cpu_time, p.io_bytes));
            let Some(dt) = dt else { continue };
            if p.pid == 0 || input.own.contains(&p.pid) || first {
                continue;
            }
            let (started, cpu_100ns, io) = match self.prev.get(&(p.pid, p.create_time)) {
                Some(&(cpu, io)) => (false, (p.cpu_time - cpu).max(0), p.io_bytes.saturating_sub(io)),
                // New since the last sample: everything it has done happened in this interval.
                None => (true, p.cpu_time.max(0), p.io_bytes),
            };
            let cpu = (cpu_100ns as f64 / 10_000.0 / dt * 100.0) as f32;
            let io_mb_s = io as f64 / MB / (dt / 1000.0);

            if Some(p.pid) == input.game_pid {
                *game_cpu.get_or_insert(0.0) += cpu;
                game_io += io_mb_s;
                continue;
            }
            let e = apps.entry(p.name.to_ascii_lowercase()).or_insert_with(|| AppActivity {
                name: p.name.clone(),
                cpu: 0.0,
                io_mb_s: 0.0,
                started: false,
            });
            e.cpu += cpu;
            e.io_mb_s += io_mb_s as f32;
            e.started |= started;
        }
        self.prev = next;
        let dt = dt?;

        let mut all: Vec<AppActivity> = apps.into_values().filter(|a| a.cpu >= 1.0 || a.io_mb_s >= 0.5).collect();
        all.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        let mut top: Vec<AppActivity> = all.iter().take(TOP_CPU).cloned().collect();
        all.sort_by(|a, b| b.io_mb_s.total_cmp(&a.io_mb_s));
        for a in all.into_iter().filter(|a| a.io_mb_s >= 0.5) {
            if top.len() >= TOP_CPU + TOP_IO {
                break;
            }
            if !top.iter().any(|t| t.name == a.name) {
                top.push(a);
            }
        }

        Some(ActivityTick {
            t_ms: input.t_ms,
            dt_ms: dt,
            total_cpu_pct: input.total_cpu_pct,
            game_cpu: game_cpu.or(input.game_pid.map(|_| 0.0)),
            game_io_mb_s: game_io as f32,
            disk_mb_s: input.disk_bytes_per_sec.map(|b| (b.max(0.0) / MB) as f32),
            net_mb_s: net.map(|b| (b as f64 / MB / (dt / 1000.0)) as f32),
            apps: top,
        })
    }
}

/// The outcome of matching one stutter.
#[derive(Debug, Clone, PartialEq)]
pub enum Resolution {
    /// Samples after the spike haven't arrived yet; ask again later.
    Pending,
    /// There are no samples around the spike (the sampler wasn't running), so nothing can be said.
    NoData,
    Cause(StutterCause),
}

/// The last 20 s of activity.
#[derive(Debug, Default)]
pub struct ActivityLog {
    ticks: VecDeque<ActivityTick>,
}

struct Candidate {
    kind: CauseKind,
    process: Option<String>,
    /// How far past its threshold the burst went; 1.0 is just at it.
    score: f32,
    detail: String,
}

impl ActivityLog {
    pub fn clear(&mut self) {
        self.ticks.clear();
    }

    pub fn latest_t(&self) -> Option<f64> {
        self.ticks.back().map(|t| t.t_ms)
    }

    pub fn push(&mut self, tick: ActivityTick) {
        let cutoff = tick.t_ms - KEEP_MS;
        self.ticks.push_back(tick);
        while self.ticks.front().is_some_and(|t| t.t_ms < cutoff) {
            self.ticks.pop_front();
        }
    }

    /// Explains a spike at `t_ms` (QPC clock). `game` is the game's display name, used in descriptions.
    pub fn explain(&self, t_ms: f64, game: &str) -> Resolution {
        let Some(latest) = self.latest_t() else { return Resolution::Pending };
        if latest < t_ms + MATCH_MS {
            return Resolution::Pending;
        }
        let (from, to) = (t_ms - MATCH_MS, t_ms + MATCH_MS);
        let window: Vec<&ActivityTick> = self.ticks.iter().filter(|k| k.t_ms > from && k.t_ms - k.dt_ms < to).collect();
        let baseline: Vec<&ActivityTick> =
            self.ticks.iter().filter(|k| k.t_ms <= from && k.t_ms > from - BASELINE_MS).collect();
        if window.is_empty() || baseline.len() < 2 {
            return Resolution::NoData;
        }

        let mut candidates = Vec::new();
        candidates.extend(background_app(&window, &baseline));
        candidates.extend(disk_burst(&window, &baseline, game));
        candidates.extend(network_burst(&window, &baseline));
        candidates.extend(cpu_spike(&window, &baseline, game));
        candidates.extend(shader_compile(&window, &baseline));

        // Strongest burst wins; on a tie the earlier (more specific) kind does.
        let best = candidates.into_iter().reduce(|a, b| if b.score > a.score { b } else { a });
        Resolution::Cause(match best {
            Some(c) => StutterCause { kind: c.kind, process: c.process, detail: c.detail },
            None => StutterCause {
                kind: CauseKind::Unknown,
                process: None,
                detail: "Nothing stood out in the half-second around this spike: no CPU, disk or network burst and \
                         no background app waking up."
                    .into(),
            },
        })
    }
}

fn max_of(ticks: &[&ActivityTick], f: impl Fn(&ActivityTick) -> Option<f32>) -> Option<f32> {
    ticks.iter().filter_map(|t| f(t)).reduce(f32::max)
}

fn median_of(ticks: &[&ActivityTick], f: impl Fn(&ActivityTick) -> Option<f32>) -> Option<f32> {
    let mut v: Vec<f32> = ticks.iter().filter_map(|t| f(t)).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f32::total_cmp);
    Some(v[v.len() / 2])
}

/// Usual CPU of an app over the baseline. An app missing from a sample was quieter than everything listed.
fn app_baseline(baseline: &[&ActivityTick], key: &str) -> f32 {
    let sum: f32 =
        baseline.iter().map(|t| t.apps.iter().find(|a| a.name.eq_ignore_ascii_case(key)).map_or(0.0, |a| a.cpu)).sum();
    sum / baseline.len() as f32
}

fn background_app(window: &[&ActivityTick], baseline: &[&ActivityTick]) -> Option<Candidate> {
    let mut best: Option<Candidate> = None;
    for app in window.iter().flat_map(|t| t.apps.iter()) {
        let burst = max_of(window, |t| t.apps.iter().find(|a| a.name.eq_ignore_ascii_case(&app.name)).map(|a| a.cpu))
            .unwrap_or(0.0);
        let started = window.iter().any(|t| t.apps.iter().any(|a| a.started && a.name.eq_ignore_ascii_case(&app.name)));
        let base = app_baseline(baseline, &app.name);
        let woke = burst >= WAKE_CPU && burst >= base * WAKE_RATIO + 10.0;
        let launched = started && burst >= STARTED_CPU;
        if !(woke || launched) {
            continue;
        }
        let score = ((burst - base) / WAKE_CPU).max(if launched { 1.0 } else { 0.0 });
        if best.as_ref().is_some_and(|b| b.score >= score) {
            continue;
        }
        let detail = if launched {
            format!("{} started and used {:.0}% of a CPU core.", app.name, burst)
        } else {
            format!("{} jumped from {:.0}% to {:.0}% of a CPU core.", app.name, base, burst)
        };
        best = Some(Candidate { kind: CauseKind::BackgroundApp, process: Some(app.name.clone()), score, detail });
    }
    best
}

fn disk_burst(window: &[&ActivityTick], baseline: &[&ActivityTick], game: &str) -> Option<Candidate> {
    let peak = max_of(window, |t| t.disk_mb_s)?;
    let usual = median_of(baseline, |t| t.disk_mb_s).unwrap_or(0.0);
    let threshold = DISK_MB_S.max(usual * 4.0 + 5.0);
    if peak < threshold {
        return None;
    }
    // Name whoever did the most I/O in the window, which may be the game itself (loading or streaming).
    let game_io = max_of(window, |t| Some(t.game_io_mb_s)).unwrap_or(0.0);
    let app = window
        .iter()
        .flat_map(|t| t.apps.iter())
        .max_by(|a, b| a.io_mb_s.total_cmp(&b.io_mb_s))
        .filter(|a| a.io_mb_s >= 1.0);
    let busiest = match app {
        Some(a) if a.io_mb_s >= game_io => Some((a.name.clone(), a.io_mb_s)),
        _ if game_io >= 1.0 => Some((game.to_owned(), game_io)),
        _ => None,
    };
    let mut detail = format!("Disk activity jumped to {peak:.0} MB/s (usually {usual:.0} MB/s).");
    if let Some((name, mb)) = &busiest {
        detail.push_str(&format!(" Busiest: {name} at {mb:.0} MB/s."));
    }
    Some(Candidate { kind: CauseKind::DiskIo, process: busiest.map(|b| b.0), score: peak / threshold, detail })
}

fn network_burst(window: &[&ActivityTick], baseline: &[&ActivityTick]) -> Option<Candidate> {
    let peak = max_of(window, |t| t.net_mb_s)?;
    let usual = median_of(baseline, |t| t.net_mb_s).unwrap_or(0.0);
    let threshold = NET_MB_S.max(usual * 4.0 + 1.0);
    (peak >= threshold).then(|| Candidate {
        kind: CauseKind::Network,
        process: None,
        score: peak / threshold,
        detail: format!(
            "Network traffic jumped to {:.0} Mbps (usually {:.0} Mbps).",
            peak * 8.0 * 1.048_576,
            usual * 8.0 * 1.048_576
        ),
    })
}

fn cpu_spike(window: &[&ActivityTick], baseline: &[&ActivityTick], game: &str) -> Option<Candidate> {
    let peak = max_of(window, |t| t.total_cpu_pct)?;
    let usual = median_of(baseline, |t| t.total_cpu_pct)?;
    if peak < usual + CPU_SPIKE_POINTS {
        return None;
    }
    // Who grew the most: the game or one of the listed apps.
    let game_growth = max_of(window, |t| t.game_cpu).unwrap_or(0.0)
        - baseline.iter().filter_map(|t| t.game_cpu).sum::<f32>() / baseline.len() as f32;
    let app = window
        .iter()
        .flat_map(|t| t.apps.iter())
        .map(|a| (a.name.as_str(), a.cpu - app_baseline(baseline, &a.name)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let process = match app {
        Some((name, growth)) if growth > game_growth && growth >= 10.0 => Some(name.to_owned()),
        _ if game_growth >= 10.0 => Some(game.to_owned()),
        _ => None,
    };
    let mut detail = format!("Total CPU use jumped from {usual:.0}% to {peak:.0}%.");
    if let Some(p) = &process {
        detail.push_str(&format!(" Biggest increase: {p}."));
    }
    Some(Candidate { kind: CauseKind::CpuSpike, process, score: (peak - usual) / CPU_SPIKE_POINTS, detail })
}

fn shader_compile(window: &[&ActivityTick], baseline: &[&ActivityTick]) -> Option<Candidate> {
    let peak = max_of(window, |t| t.game_cpu)?;
    let usual = baseline.iter().filter_map(|t| t.game_cpu).sum::<f32>() / baseline.len() as f32;
    let threshold = SHADER_EXTRA_CPU.max(usual * 0.3);
    (peak - usual >= threshold).then(|| Candidate {
        kind: CauseKind::ShaderCompile,
        process: None,
        score: (peak - usual) / threshold,
        detail: format!(
            "The game's own CPU use jumped from {:.1} to {:.1} cores' worth with nothing else busy. That's the \
             pattern of shader compilation, but it could also be loading or heavy game logic.",
            usual / 100.0,
            peak / 100.0
        ),
    })
}

/// Groups matched causes, most common first.
pub fn summarize<'a>(causes: impl Iterator<Item = &'a StutterCause>) -> Vec<CauseCount> {
    let mut counts: Vec<CauseCount> = Vec::new();
    for c in causes {
        match counts.iter_mut().find(|n| n.kind == c.kind && n.process == c.process) {
            Some(n) => n.count += 1,
            None => counts.push(CauseCount { kind: c.kind, process: c.process.clone(), count: 1 }),
        }
    }
    counts.sort_by(|a, b| b.count.cmp(&a.count).then(a.kind.cmp(&b.kind)));
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, name: &str, cpu_ms: i64, io_mb: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: 0,
            name: name.into(),
            session_id: 1,
            create_time: pid as i64,
            cpu_time: cpu_ms * 10_000,
            private_working_set: 0,
            io_bytes: io_mb * 1024 * 1024,
        }
    }

    #[test]
    fn tracker_turns_cpu_time_into_core_share_and_groups_by_name() {
        let own = HashSet::from([99]);
        let mut t = ActivityTracker::default();
        let ps0 = [
            proc(1, "chrome.exe", 0, 0),
            proc(2, "chrome.exe", 0, 0),
            proc(5, "cs2.exe", 0, 0),
            proc(99, "frameculprit.exe", 0, 0),
        ];
        let a = ActivityInput {
            t_ms: 0.0,
            processes: &ps0,
            total_cpu_pct: Some(10.0),
            game_pid: Some(5),
            own: &own,
            disk_bytes_per_sec: None,
            net_bytes_total: Some(0),
        };
        assert!(t.tick(&a).is_none());
        // 250 ms later: chrome used 50 + 25 ms (30% of a core), the game 500 ms (two cores), FrameCulprit 200 ms.
        let ps1 = [
            proc(1, "chrome.exe", 50, 0),
            proc(2, "Chrome.exe", 25, 4),
            proc(5, "cs2.exe", 500, 1),
            proc(99, "frameculprit.exe", 200, 0),
        ];
        let a = ActivityInput { t_ms: 250.0, processes: &ps1, net_bytes_total: Some(1024 * 1024), ..a };
        let k = t.tick(&a).unwrap();
        assert_eq!(k.dt_ms, 250.0);
        assert_eq!(k.game_cpu, Some(200.0));
        assert_eq!(k.game_io_mb_s, 4.0);
        assert_eq!(k.net_mb_s, Some(4.0));
        assert_eq!(k.apps.len(), 1, "FrameCulprit is never listed");
        assert_eq!(k.apps[0].cpu, 30.0);
        assert_eq!(k.apps[0].io_mb_s, 16.0);
        assert!(!k.apps[0].started);
    }

    #[test]
    fn tracker_flags_processes_that_started() {
        let own = HashSet::new();
        let mut t = ActivityTracker::default();
        let ps0 = [proc(1, "a.exe", 0, 0)];
        let a = ActivityInput {
            t_ms: 0.0,
            processes: &ps0,
            total_cpu_pct: None,
            game_pid: None,
            own: &own,
            disk_bytes_per_sec: None,
            net_bytes_total: None,
        };
        t.tick(&a);
        let ps1 = [proc(1, "a.exe", 0, 0), proc(7, "updater.exe", 40, 0)];
        let k = t.tick(&ActivityInput { t_ms: 250.0, processes: &ps1, ..a }).unwrap();
        assert_eq!(k.apps[0].name, "updater.exe");
        assert!(k.apps[0].started);
        assert_eq!(k.apps[0].cpu, 16.0);
        assert_eq!(k.game_cpu, None);
        assert_eq!(k.net_mb_s, None);
    }

    /// A quiet PC: game on two cores, 30% total CPU, a little disk and network.
    fn quiet(t: f64) -> ActivityTick {
        ActivityTick {
            t_ms: t,
            dt_ms: 250.0,
            total_cpu_pct: Some(30.0),
            game_cpu: Some(200.0),
            game_io_mb_s: 0.5,
            disk_mb_s: Some(1.0),
            net_mb_s: Some(0.1),
            apps: vec![AppActivity { name: "Discord.exe".into(), cpu: 3.0, io_mb_s: 0.0, started: false }],
        }
    }

    /// 6 s of quiet samples with `spike` applied to the samples at 3.0 and 3.25 s; the stutter is at 3.1 s.
    fn log_with(spike: impl Fn(&mut ActivityTick)) -> ActivityLog {
        let mut log = ActivityLog::default();
        for i in 1..=24 {
            let mut k = quiet(i as f64 * 250.0);
            if k.t_ms == 3000.0 || k.t_ms == 3250.0 {
                spike(&mut k);
            }
            log.push(k);
        }
        log
    }

    fn cause(log: &ActivityLog) -> StutterCause {
        match log.explain(3100.0, "Counter-Strike 2") {
            Resolution::Cause(c) => c,
            other => panic!("expected a cause, got {other:?}"),
        }
    }

    #[test]
    fn nothing_unusual_is_unknown() {
        let c = cause(&log_with(|_| {}));
        assert_eq!(c.kind, CauseKind::Unknown);
        assert_eq!(c.process, None);
    }

    #[test]
    fn a_waking_background_app_is_named() {
        let c = cause(&log_with(|k| {
            k.apps.push(AppActivity { name: "OneDrive.exe".into(), cpu: 85.0, io_mb_s: 0.0, started: false });
            k.total_cpu_pct = Some(35.0);
        }));
        assert_eq!(c.kind, CauseKind::BackgroundApp);
        assert_eq!(c.process.as_deref(), Some("OneDrive.exe"));
        assert!(c.detail.contains("0% to 85%"), "{}", c.detail);
    }

    #[test]
    fn steady_background_use_is_not_waking_up() {
        // Discord at 3% rising to 9% is noise, not a wake-up.
        let c = cause(&log_with(|k| k.apps[0].cpu = 9.0));
        assert_eq!(c.kind, CauseKind::Unknown);
    }

    #[test]
    fn disk_burst_names_the_busiest_process() {
        let c = cause(&log_with(|k| {
            k.disk_mb_s = Some(120.0);
            k.apps.push(AppActivity { name: "steam.exe".into(), cpu: 4.0, io_mb_s: 95.0, started: false });
        }));
        assert_eq!(c.kind, CauseKind::DiskIo);
        assert_eq!(c.process.as_deref(), Some("steam.exe"));
    }

    #[test]
    fn game_loading_from_disk_is_attributed_to_the_game() {
        let c = cause(&log_with(|k| {
            k.disk_mb_s = Some(80.0);
            k.game_io_mb_s = 70.0;
        }));
        assert_eq!(c.kind, CauseKind::DiskIo);
        assert_eq!(c.process.as_deref(), Some("Counter-Strike 2"));
    }

    #[test]
    fn network_burst() {
        let c = cause(&log_with(|k| k.net_mb_s = Some(6.0)));
        assert_eq!(c.kind, CauseKind::Network);
        assert!(c.detail.contains("50 Mbps"), "{}", c.detail);
    }

    #[test]
    fn game_cpu_jump_is_only_a_possible_shader_compile() {
        let c = cause(&log_with(|k| k.game_cpu = Some(330.0)));
        assert_eq!(c.kind, CauseKind::ShaderCompile);
        assert!(c.detail.contains("could also be"), "never stated as certain");
    }

    #[test]
    fn cpu_spike_without_a_single_culprit() {
        // Total CPU jumps 20 points but no listed app or the game grew much: spread across many processes.
        let c = cause(&log_with(|k| k.total_cpu_pct = Some(52.0)));
        assert_eq!(c.kind, CauseKind::CpuSpike);
        assert_eq!(c.process, None);
    }

    #[test]
    fn waits_for_samples_after_the_spike_and_reports_gaps() {
        let mut log = ActivityLog::default();
        for i in 1..=13 {
            log.push(quiet(i as f64 * 250.0));
        }
        assert_eq!(log.explain(3100.0, "g"), Resolution::Pending, "needs samples up to 3.6 s");
        assert_eq!(ActivityLog::default().explain(3100.0, "g"), Resolution::Pending);
        // Samples exist only long after the spike: the sampler wasn't running then.
        let mut late = ActivityLog::default();
        for i in 40..=50 {
            late.push(quiet(i as f64 * 250.0));
        }
        assert_eq!(late.explain(3100.0, "g"), Resolution::NoData);
    }

    #[test]
    fn summary_groups_and_orders_by_count() {
        let c = |kind, p: Option<&str>| StutterCause { kind, process: p.map(str::to_owned), detail: String::new() };
        let causes = [
            c(CauseKind::DiskIo, Some("steam.exe")),
            c(CauseKind::Unknown, None),
            c(CauseKind::DiskIo, Some("steam.exe")),
            c(CauseKind::DiskIo, Some("game")),
        ];
        let s = summarize(causes.iter());
        assert_eq!(s[0], CauseCount { kind: CauseKind::DiskIo, process: Some("steam.exe".into()), count: 2 });
        assert_eq!(s.len(), 3);
        assert_eq!(s[1].kind, CauseKind::DiskIo, "ties keep kind order");
    }
}
