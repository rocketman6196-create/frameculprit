//! Session reports: what a whole play session looked like, saved when the game exits.
//!
//! Lows over a long session need every frame time, but a three-hour session at 300 FPS is over three million
//! frames. A log-scale histogram with 1% wide buckets keeps them in a few kilobytes, and percentiles read from
//! it are within 1% of exact.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::bottleneck::cause_label;
use crate::model::{CauseCount, Snapshot, VerdictKind, VerdictState};
use crate::timeline::{StutterLog, Timeline, TimelineBuilder};

/// Sessions shorter than this aren't saved: alt-tabbing through a launcher isn't a session.
pub const MIN_SESSION_S: f64 = 60.0;

const HIST_MIN_MS: f64 = 0.25;
const HIST_STEP: f64 = 1.01;
const HIST_BUCKETS: usize = 1100; // 0.25 ms × 1.01^1100 ≈ 14 s

/// Frame times on a log scale (each bucket 1% wider than the last).
#[derive(Debug, Clone, PartialEq)]
pub struct FrameHistogram {
    counts: Vec<u32>,
    frames: u64,
    total_ms: f64,
}

impl Default for FrameHistogram {
    fn default() -> Self {
        Self { counts: vec![0; HIST_BUCKETS], frames: 0, total_ms: 0.0 }
    }
}

impl FrameHistogram {
    pub fn push(&mut self, ms: f32) {
        let ms = ms as f64;
        if !(ms.is_finite() && ms > 0.0) {
            return;
        }
        let i = ((ms / HIST_MIN_MS).ln() / HIST_STEP.ln()).floor().clamp(0.0, (HIST_BUCKETS - 1) as f64) as usize;
        self.counts[i] += 1;
        self.frames += 1;
        self.total_ms += ms;
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Exact: frames over the time they took.
    pub fn avg_fps(&self) -> Option<f32> {
        (self.total_ms > 0.0).then_some((self.frames as f64 * 1000.0 / self.total_ms) as f32)
    }

    /// Nearest-rank percentile of frame time, at the bucket's geometric middle.
    pub fn percentile_ms(&self, p: f64) -> Option<f32> {
        if self.frames == 0 {
            return None;
        }
        let rank = ((p * self.frames as f64).ceil() as u64).clamp(1, self.frames);
        let mut seen = 0u64;
        for (i, &c) in self.counts.iter().enumerate() {
            seen += c as u64;
            if seen >= rank {
                return Some((HIST_MIN_MS * HIST_STEP.powf(i as f64 + 0.5)) as f32);
            }
        }
        None
    }

    /// Frame time at each of [`PCT_POINTS`], for the percentile chart; empty below 100 frames.
    pub fn percentile_curve(&self) -> Vec<f32> {
        if self.frames < 100 {
            return Vec::new();
        }
        PCT_POINTS.iter().filter_map(|p| self.percentile_ms(*p)).collect()
    }

    /// FPS at the 99th / 99.9th percentile frame time, with the same minimum frame counts as the live view.
    pub fn lows(&self) -> (Option<f32>, Option<f32>) {
        let low =
            |p: f64, min: u64| (self.frames >= min).then(|| self.percentile_ms(p)).flatten().map(|ms| 1000.0 / ms);
        (low(0.99, 100), low(0.999, 1000))
    }
}

/// Percentiles of frame time stored with each report, for the A/B chart (0.999 is the 0.1% low).
pub const PCT_POINTS: [f64; 16] =
    [0.01, 0.05, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 0.95, 0.97, 0.99, 0.995, 0.999];

/// A whole play session, or a timed benchmark run. Benchmarks were removed in 1.2.0; the kind stays so the runs
/// saved before still open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ReportKind {
    #[default]
    Session,
    Benchmark,
}

impl ReportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ReportKind::Session => "session",
            ReportKind::Benchmark => "benchmark",
        }
    }
}

/// What the run happened on, so a comparison can say what changed in between.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct RunEnv {
    pub cpu: Option<String>,
    pub gpu: Option<String>,
    pub gpu_driver: Option<String>,
    /// "Windows 11 24H2 (build 26100.2314)".
    pub windows: Option<String>,
    /// The game executable's file version, e.g. "1.40.2.7".
    pub game_version: Option<String>,
}

/// A finished session as stored and shown. Fields added after the first release default when an older row is
/// read.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionReport {
    /// Database row id; 0 until saved.
    #[ts(type = "number")]
    pub id: i64,
    pub game_exe: String,
    pub game_name: String,
    /// Unix time in milliseconds.
    pub started_ms: f64,
    pub ended_ms: f64,
    pub duration_s: f64,
    /// Frames captured; 0 when frame timing was off.
    #[ts(type = "number")]
    pub frames: u64,
    /// With Frame Generation, this counts the generated frames too.
    pub avg_fps: Option<f32>,
    /// Frames the game rendered a second, when Frame Generation added others. The lows, stutters and percentiles are
    /// of these frames.
    #[serde(default)]
    pub rendered_fps: Option<f32>,
    pub low1_fps: Option<f32>,
    pub low01_fps: Option<f32>,
    pub stutters: u32,
    pub causes: Vec<CauseCount>,
    /// How many moments without a stutter were checked the same way, and what was busy at them. An app counts as a
    /// culprit only if it's found at stutters clearly more often than here. 0 on sessions saved before 1.4.0.
    #[serde(default)]
    pub ordinary_checks: u32,
    #[serde(default)]
    pub ordinary: Vec<CauseCount>,
    pub cpu_peak_c: Option<f32>,
    pub gpu_peak_c: Option<f32>,
    pub ram_peak_mb: Option<f32>,
    pub ram_peak_pct: Option<f32>,
    pub game_ram_peak_mb: Option<f32>,
    /// The verdict shown for the most seconds, and for what share of them.
    pub verdict: Option<VerdictKind>,
    pub verdict_share: Option<f32>,
    pub profile: Option<String>,
    #[serde(default)]
    pub kind: ReportKind,
    /// "Benchmark · 60 s", on runs saved before 1.2.0.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub env: RunEnv,
    /// Frame time in ms at each of [`PCT_POINTS`]; empty without frame timing.
    #[serde(default)]
    pub frame_pcts: Vec<f32>,
    /// CSV files written for this run (frame times, sensors), full paths.
    #[serde(default)]
    pub files: Vec<String>,
}

impl SessionReport {
    pub fn stutters_per_hour(&self) -> Option<f32> {
        (self.frames > 0 && self.duration_s > 0.0).then_some(self.stutters as f32 / (self.duration_s / 3600.0) as f32)
    }
}

/// Collects a session second by second. Frame data comes from the capture, which sees every frame.
#[derive(Debug, Default)]
pub struct SessionRecorder {
    cpu_peak: Option<f32>,
    gpu_peak: Option<f32>,
    ram_peak_mb: Option<f32>,
    ram_peak_pct: Option<f32>,
    game_ram_peak: Option<f32>,
    verdicts: HashMap<VerdictKind, u32>,
    timeline: TimelineBuilder,
}

fn max(a: Option<f32>, b: Option<f32>) -> Option<f32> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.max(y)),
        (x, y) => x.or(y),
    }
}

impl SessionRecorder {
    /// Adds one second. `worst_ms` is the longest frame since the last call.
    pub fn tick(&mut self, s: &Snapshot, worst_ms: Option<f32>) {
        self.timeline.tick(s, worst_ms);
        self.cpu_peak = max(self.cpu_peak, s.cpu.temp_c.value);
        self.gpu_peak = max(self.gpu_peak, s.gpu.as_ref().and_then(|g| g.temp_c.value));
        self.ram_peak_mb = max(self.ram_peak_mb, Some(s.ram.used_mb));
        self.ram_peak_pct = max(self.ram_peak_pct, Some(s.ram.used_pct));
        self.game_ram_peak = max(self.game_ram_peak, s.ram.game_mb);
        if let (VerdictState::Ready, Some(k)) = (s.verdict.state, s.verdict.kind) {
            *self.verdicts.entry(k).or_default() += 1;
        }
    }

    /// How the session went over time, for the graphs in its report.
    pub fn timeline(&self, stutters: StutterLog) -> Option<Timeline> {
        self.timeline.finish(stutters)
    }

    /// The report, given the capture's frame data for the whole session: `frames` are the rendered ones, and
    /// `generated` is how many Frame Generation added on top.
    #[allow(clippy::too_many_arguments)]
    pub fn finish(
        &self,
        game_exe: &str,
        game_name: &str,
        started_ms: f64,
        ended_ms: f64,
        frames: &FrameHistogram,
        generated: u64,
        stutters: u32,
        causes: Vec<CauseCount>,
        profile: Option<String>,
    ) -> SessionReport {
        let (low1, low01) = frames.lows();
        let shown = frames.frames() + generated;
        let per_frame = if frames.frames() > 0 { shown as f32 / frames.frames() as f32 } else { 1.0 };
        let total: u32 = self.verdicts.values().sum();
        let top = self.verdicts.iter().max_by_key(|(k, n)| (**n, std::cmp::Reverse(**k as u8)));
        SessionReport {
            id: 0,
            game_exe: game_exe.to_ascii_lowercase(),
            game_name: game_name.to_owned(),
            started_ms,
            ended_ms,
            duration_s: ((ended_ms - started_ms) / 1000.0).max(0.0),
            frames: shown,
            avg_fps: frames.avg_fps().map(|fps| fps * per_frame),
            // A few generated frames in a long session (a menu, a quick try) aren't worth a second number.
            rendered_fps: frames.avg_fps().filter(|_| per_frame >= 1.05),
            low1_fps: low1,
            low01_fps: low01,
            stutters,
            causes,
            cpu_peak_c: self.cpu_peak,
            gpu_peak_c: self.gpu_peak,
            ram_peak_mb: self.ram_peak_mb,
            ram_peak_pct: self.ram_peak_pct,
            game_ram_peak_mb: self.game_ram_peak,
            verdict: top.map(|(k, _)| *k),
            verdict_share: top.map(|(_, n)| *n as f32 / total as f32),
            profile,
            frame_pcts: frames.percentile_curve(),
            ..Default::default()
        }
    }
}

/// One line of "compared with last time".
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Comparison {
    pub label: String,
    pub current: String,
    pub previous: String,
    /// "+12%", "−3 °C"; `None` when either side is missing.
    pub change: Option<String>,
    /// Whether the change is an improvement; `None` when it's too small to matter.
    pub better: Option<bool>,
}

/// Compares two sessions of the same game. Changes under 3% (or 2 °C) are called unchanged.
pub fn compare(cur: &SessionReport, prev: &SessionReport) -> Vec<Comparison> {
    let fps = |v: Option<f32>| v.map_or("—".into(), |v| format!("{v:.0}"));
    let temp = |v: Option<f32>| v.map_or("—".into(), |v| format!("{v:.0} °C"));
    let pct_line = |label: &str, c: Option<f32>, p: Option<f32>, higher_better: bool| {
        let (change, better) = match (c, p) {
            (Some(c), Some(p)) if p > 0.0 => {
                let d = (c - p) / p * 100.0;
                let better = (d.abs() >= 3.0).then_some((d > 0.0) == higher_better);
                (Some(format!("{}{:.0}%", if d >= 0.0 { "+" } else { "−" }, d.abs())), better)
            }
            _ => (None, None),
        };
        Comparison { label: label.into(), current: fps(c), previous: fps(p), change, better }
    };
    let temp_line = |label: &str, c: Option<f32>, p: Option<f32>| {
        let (change, better) = match (c, p) {
            (Some(c), Some(p)) => {
                let d = c - p;
                (
                    Some(format!("{}{:.0} °C", if d >= 0.0 { "+" } else { "−" }, d.abs())),
                    (d.abs() >= 2.0).then_some(d < 0.0),
                )
            }
            _ => (None, None),
        };
        Comparison { label: label.into(), current: temp(c), previous: temp(p), change, better }
    };

    let mut lines = vec![
        pct_line("Average FPS", cur.avg_fps, prev.avg_fps, true),
        pct_line("1% low", cur.low1_fps, prev.low1_fps, true),
        pct_line("0.1% low", cur.low01_fps, prev.low01_fps, true),
    ];
    if cur.rendered_fps.is_some() && prev.rendered_fps.is_some() {
        lines.insert(1, pct_line("Rendered FPS", cur.rendered_fps, prev.rendered_fps, true));
    }
    let (cs, ps) = (cur.stutters_per_hour(), prev.stutters_per_hour());
    let mut stutters = pct_line("Stutters per hour", cs, ps, false);
    if let (Some(c), Some(p)) = (cs, ps) {
        // From zero, a percentage means nothing; say it plainly.
        if p == 0.0 {
            stutters.change = Some(if c == 0.0 { "same".into() } else { "new".into() });
            stutters.better = (c > 0.0).then_some(false);
        }
    }
    lines.push(stutters);
    lines.push(temp_line("CPU peak", cur.cpu_peak_c, prev.cpu_peak_c));
    lines.push(temp_line("GPU peak", cur.gpu_peak_c, prev.gpu_peak_c));
    lines
}

/// One thing that was different about a run: "Graphics driver", from what, to what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub what: &'static str,
    pub before: String,
    pub after: String,
}

/// What changed between two runs, one line each: "Graphics driver: 566.36 -> 572.16".
pub fn changes(cur: &SessionReport, prev: &SessionReport) -> Vec<String> {
    changed(cur, prev).into_iter().map(|c| format!("{}: {} \u{2192} {}", c.what, c.before, c.after)).collect()
}

/// What changed between two runs besides the game itself: driver, Windows, game version, hardware, profile.
pub fn changed(cur: &SessionReport, prev: &SessionReport) -> Vec<Change> {
    let mut out = Vec::new();
    let mut line = |what: &'static str, a: &Option<String>, b: &Option<String>| {
        if let (Some(now), Some(before)) = (a, b)
            && now != before
        {
            out.push(Change { what, before: before.clone(), after: now.clone() });
        }
    };
    line("Graphics card", &cur.env.gpu, &prev.env.gpu);
    line("Processor", &cur.env.cpu, &prev.env.cpu);
    line("Graphics driver", &cur.env.gpu_driver, &prev.env.gpu_driver);
    line("Windows", &cur.env.windows, &prev.env.windows);
    line("Game version", &cur.env.game_version, &prev.env.game_version);
    if cur.profile != prev.profile {
        let name = |p: &Option<String>| p.clone().unwrap_or_else(|| "none".into());
        out.push(Change { what: "Profile", before: name(&prev.profile), after: name(&cur.profile) });
    }
    out
}

/// A report as opened from the history, with the run it's compared with: the previous one of the same game and
/// kind, or one the user picked (A/B).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionReportView {
    pub report: SessionReport,
    pub previous: Option<SessionReport>,
    pub comparison: Vec<Comparison>,
    /// "3 disk I/O (steam.exe), 1 unknown".
    pub causes_text: String,
    /// "Graphics driver: 566.36 -> 572.16", for the comparison.
    pub changes: Vec<String>,
}

impl SessionReportView {
    pub fn new(report: SessionReport, previous: Option<SessionReport>) -> Self {
        let comparison = previous.as_ref().map(|p| compare(&report, p)).unwrap_or_default();
        let changes = previous.as_ref().map(|p| changes(&report, p)).unwrap_or_default();
        let causes_text = causes_text(&report.causes);
        Self { report, previous, comparison, causes_text, changes }
    }
}

/// "3 disk I/O (steam.exe), 1 unknown".
pub fn causes_text(causes: &[CauseCount]) -> String {
    causes
        .iter()
        .map(|c| match &c.process {
            Some(p) => format!("{} {} ({p})", c.count, cause_label(c.kind)),
            None => format!("{} {}", c.count, cause_label(c.kind)),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Merges new cause counts into a running total.
pub fn add_causes(total: &mut Vec<CauseCount>, more: &[CauseCount]) {
    for m in more {
        match total.iter_mut().find(|t| t.kind == m.kind && t.process == m.process) {
            Some(t) => t.count += m.count,
            None => total.push(m.clone()),
        }
    }
    total.sort_by(|a, b| b.count.cmp(&a.count).then(a.kind.cmp(&b.kind)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CauseKind;

    #[test]
    fn histogram_matches_exact_statistics_within_a_percent() {
        let mut h = FrameHistogram::default();
        let mut all = Vec::new();
        // 100 000 frames around 4 ms with a slow tail, like a 240 FPS game with hitches.
        for i in 0..100_000u32 {
            let ms = 4.0 + (i % 97) as f32 * 0.01 + if i % 500 == 0 { 25.0 } else { 0.0 };
            h.push(ms);
            all.push(ms);
        }
        let exact_avg = all.len() as f64 * 1000.0 / all.iter().map(|v| *v as f64).sum::<f64>();
        assert!((h.avg_fps().unwrap() as f64 - exact_avg).abs() < 1e-3, "average is exact");
        all.sort_by(f32::total_cmp);
        for p in [0.99, 0.999] {
            let exact = all[(p * all.len() as f64).ceil() as usize - 1];
            let approx = h.percentile_ms(p).unwrap();
            assert!((approx - exact).abs() / exact < 0.01, "p{p}: {approx} vs {exact}");
        }
        let (l1, l01) = h.lows();
        assert!(l1.is_some() && l01.is_some());
    }

    #[test]
    fn generated_frames_count_in_the_average_and_are_told_apart() {
        let mut h = FrameHistogram::default();
        for _ in 0..1000 {
            h.push(20.0);
        }
        let finish = |generated| {
            SessionRecorder::default().finish("g.exe", "G", 0.0, 20_000.0, &h, generated, 0, Vec::new(), None)
        };
        let with = finish(1500);
        assert_eq!(with.frames, 2500);
        assert!((with.avg_fps.unwrap() - 125.0).abs() < 0.01);
        assert!((with.rendered_fps.unwrap() - 50.0).abs() < 0.01);
        assert!((with.low1_fps.unwrap() - 50.0).abs() < 0.5);
        let without = finish(0);
        assert_eq!((without.frames, without.rendered_fps), (1000, None));
        assert!((without.avg_fps.unwrap() - 50.0).abs() < 0.01);

        assert!(compare(&with, &with).iter().any(|l| l.label == "Rendered FPS"));
        assert!(!compare(&with, &without).iter().any(|l| l.label == "Rendered FPS"));
    }

    #[test]
    fn lows_need_enough_frames_and_garbage_is_ignored() {
        let mut h = FrameHistogram::default();
        for _ in 0..150 {
            h.push(10.0);
        }
        h.push(f32::NAN);
        h.push(-1.0);
        assert_eq!(h.frames(), 150);
        let (l1, l01) = h.lows();
        assert!((l1.unwrap() - 100.0).abs() < 1.0);
        assert_eq!(l01, None);
        assert_eq!(FrameHistogram::default().avg_fps(), None);
    }

    fn report(avg: f32, low1: f32, stutters: u32, gpu: f32) -> SessionReport {
        SessionReport {
            id: 0,
            game_exe: "cs2.exe".into(),
            game_name: "Counter-Strike 2".into(),
            started_ms: 0.0,
            ended_ms: 3_600_000.0,
            duration_s: 3600.0,
            frames: 800_000,
            avg_fps: Some(avg),
            low1_fps: Some(low1),
            low01_fps: None,
            stutters,
            causes: vec![],
            cpu_peak_c: Some(70.0),
            gpu_peak_c: Some(gpu),
            ram_peak_mb: None,
            ram_peak_pct: None,
            game_ram_peak_mb: None,
            verdict: None,
            verdict_share: None,
            profile: None,
            ..Default::default()
        }
    }

    #[test]
    fn changes_name_what_differs_between_runs() {
        let mut a = report(240.0, 180.0, 0, 70.0);
        let mut b = a.clone();
        a.env = RunEnv {
            gpu_driver: Some("32.0.15.6094".into()),
            windows: Some("Windows 11 (build 26100.1)".into()),
            ..Default::default()
        };
        b.env = RunEnv {
            gpu_driver: Some("32.0.15.6614".into()),
            windows: Some("Windows 11 (build 26100.1)".into()),
            game_version: Some("1.0".into()),
            ..Default::default()
        };
        b.profile = Some("Default".into());
        assert_eq!(
            changes(&b, &a),
            vec![
                "Graphics driver: 32.0.15.6094 \u{2192} 32.0.15.6614".to_owned(),
                "Profile: none \u{2192} Default".to_owned()
            ],
            "unknown on one side isn't a change"
        );
        assert!(changes(&a, &a).is_empty());
    }

    #[test]
    fn older_reports_without_new_fields_still_load() {
        let json = r#"{"id":3,"gameExe":"cs2.exe","gameName":"CS2","startedMs":0,"endedMs":1,"durationS":1,"frames":0,
            "avgFps":null,"low1Fps":null,"low01Fps":null,"stutters":0,"causes":[],"cpuPeakC":null,"gpuPeakC":null,
            "ramPeakMb":null,"ramPeakPct":null,"gameRamPeakMb":null,"verdict":null,"verdictShare":null,"profile":null}"#;
        let r: SessionReport = serde_json::from_str(json).unwrap();
        assert_eq!((r.kind, r.env.clone(), r.frame_pcts.len()), (ReportKind::Session, RunEnv::default(), 0));
    }

    #[test]
    fn percentile_curve_rises_and_ends_at_the_tail() {
        let mut h = FrameHistogram::default();
        assert!(h.percentile_curve().is_empty());
        for i in 0..1000 {
            h.push(if i % 100 == 0 { 20.0 } else { 5.0 });
        }
        let c = h.percentile_curve();
        assert_eq!(c.len(), PCT_POINTS.len());
        assert!(c.windows(2).all(|w| w[0] <= w[1]));
        assert!((c[0] - 5.0).abs() < 0.1 && (c[15] - 20.0).abs() < 0.3, "{c:?}");
    }

    #[test]
    fn comparison_says_what_got_better_or_worse() {
        let lines = compare(&report(240.0, 180.0, 6, 74.0), &report(200.0, 182.0, 12, 79.0));
        let get = |l: &str| lines.iter().find(|c| c.label == l).unwrap().clone();
        assert_eq!(get("Average FPS").change.as_deref(), Some("+20%"));
        assert_eq!(get("Average FPS").better, Some(true));
        assert_eq!(get("1% low").better, None, "−1% is noise");
        assert_eq!(get("0.1% low").change, None);
        assert_eq!(get("Stutters per hour").change.as_deref(), Some("−50%"));
        assert_eq!(get("Stutters per hour").better, Some(true));
        assert_eq!(get("GPU peak").change.as_deref(), Some("−5 °C"));
        assert_eq!(get("GPU peak").better, Some(true));
        assert_eq!(get("CPU peak").better, None);

        let from_zero = compare(&report(240.0, 180.0, 3, 74.0), &report(240.0, 180.0, 0, 74.0));
        let s = from_zero.iter().find(|c| c.label == "Stutters per hour").unwrap();
        assert_eq!((s.change.as_deref(), s.better), (Some("new"), Some(false)));
    }

    #[test]
    fn causes_add_up_across_the_session() {
        let c = |kind, p: Option<&str>, count| CauseCount { kind, process: p.map(str::to_owned), count };
        let mut total = vec![c(CauseKind::Unknown, None, 1)];
        add_causes(&mut total, &[c(CauseKind::DiskIo, Some("steam.exe"), 2), c(CauseKind::Unknown, None, 2)]);
        assert_eq!(total[0], c(CauseKind::Unknown, None, 3));
        assert_eq!(causes_text(&total), "3 unknown, 2 disk I/O (steam.exe)");
    }
}
