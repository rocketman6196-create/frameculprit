//! How a session went from start to end, for the graphs in its report: a point per second at first, and never more
//! than [`MAX_POINTS`]. When a session outgrows that, every two points become one, so a long evening takes no more
//! memory or disk than a short match.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::csv::SensorRow;
use crate::model::{CaptureState, CauseKind, Snapshot, StutterCause};

pub const MAX_POINTS: usize = 1200;
/// The longest stutters kept; a session's report has the full count.
pub const MAX_STUTTERS: usize = 1000;
/// A "frame" this long is the game being minimised or loading, not a slow frame.
const PAUSE_MS: f32 = 3_000.0;

/// One stutter of a finished session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TimelineStutter {
    /// Seconds since the session started.
    pub at_s: f32,
    pub ms: f32,
    /// `None` when FrameCulprit couldn't check what caused it.
    pub kind: Option<CauseKind>,
    pub process: Option<String>,
}

/// A finished session over time. Every list has one entry per `step_s` seconds; `null` is a gap.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Timeline {
    pub step_s: u32,
    pub fps: Vec<Option<f32>>,
    /// The longest frame, in ms.
    pub worst_ms: Vec<Option<f32>>,
    pub cpu_c: Vec<Option<f32>>,
    pub gpu_c: Vec<Option<f32>>,
    pub cpu_pct: Vec<Option<f32>>,
    pub gpu_pct: Vec<Option<f32>>,
    pub vram_mb: Vec<Option<f32>>,
    pub ram_mb: Vec<Option<f32>>,
    /// In the order they happened.
    pub stutters: Vec<TimelineStutter>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Mean {
    sum: f32,
    n: u32,
}

impl Mean {
    fn add(&mut self, v: Option<f32>) {
        if let Some(v) = v.filter(|v| v.is_finite()) {
            self.sum += v;
            self.n += 1;
        }
    }

    fn join(self, o: Self) -> Self {
        Self { sum: self.sum + o.sum, n: self.n + o.n }
    }

    fn get(self) -> Option<f32> {
        (self.n > 0).then_some(self.sum / self.n as f32)
    }
}

/// What happened in one step. Rates are averaged; temperatures and memory keep their highest.
#[derive(Debug, Clone, Copy, Default)]
struct Slot {
    fps: Mean,
    worst_ms: Option<f32>,
    cpu_c: Option<f32>,
    gpu_c: Option<f32>,
    cpu_pct: Mean,
    gpu_pct: Mean,
    vram_mb: Option<f32>,
    ram_mb: Option<f32>,
}

fn max(a: Option<f32>, b: Option<f32>) -> Option<f32> {
    a.into_iter().chain(b.filter(|v| v.is_finite())).reduce(f32::max)
}

impl Slot {
    fn join(self, o: Self) -> Self {
        Self {
            fps: self.fps.join(o.fps),
            worst_ms: max(self.worst_ms, o.worst_ms),
            cpu_c: max(self.cpu_c, o.cpu_c),
            gpu_c: max(self.gpu_c, o.gpu_c),
            cpu_pct: self.cpu_pct.join(o.cpu_pct),
            gpu_pct: self.gpu_pct.join(o.gpu_pct),
            vram_mb: max(self.vram_mb, o.vram_mb),
            ram_mb: max(self.ram_mb, o.ram_mb),
        }
    }
}

/// Builds a [`Timeline`] while the game runs.
#[derive(Debug)]
pub struct TimelineBuilder {
    start_ms: Option<f64>,
    step_s: u32,
    slots: Vec<Slot>,
}

impl Default for TimelineBuilder {
    fn default() -> Self {
        Self { start_ms: None, step_s: 1, slots: Vec::new() }
    }
}

impl TimelineBuilder {
    /// Adds one second. `worst_ms` is the longest frame since the last call.
    pub fn tick(&mut self, s: &Snapshot, worst_ms: Option<f32>) {
        let start = *self.start_ms.get_or_insert(s.game.as_ref().map_or(s.t_ms, |g| g.detected_at_ms));
        // While the game is minimised or loading, the last FPS stands still on screen; here it's a gap.
        let drawing = s.frames.state == CaptureState::Capturing;
        let row = SensorRow::from_snapshot(s);
        let mut slot = Slot {
            worst_ms: worst_ms.filter(|ms| drawing && *ms < PAUSE_MS),
            cpu_c: row.cpu_temp_c,
            gpu_c: row.gpu_temp_c,
            vram_mb: row.vram_used_mb,
            ram_mb: row.ram_used_mb,
            ..Slot::default()
        };
        slot.fps.add(row.fps.filter(|_| drawing));
        slot.cpu_pct.add(row.cpu_load_pct);
        slot.gpu_pct.add(row.gpu_load_pct);
        self.add((s.t_ms - start) / 1000.0, slot);
    }

    fn add(&mut self, at_s: f64, slot: Slot) {
        // The clock was set back past the start: there's no place for this one.
        if !(at_s.is_finite() && at_s >= 0.0) {
            return;
        }
        while at_s / self.step_s as f64 >= MAX_POINTS as f64 {
            let Some(step) = self.step_s.checked_mul(2) else { return };
            self.step_s = step;
            self.slots =
                self.slots.chunks(2).map(|p| p.iter().copied().reduce(Slot::join).unwrap_or_default()).collect();
        }
        let i = (at_s / self.step_s as f64) as usize;
        // The collector ticks about once a second, so now and then one lands just past the second it belongs to and
        // that one stays empty. A single miss isn't a gap; two in a row are.
        if self.step_s == 1
            && i == self.slots.len() + 1
            && let Some(last) = self.slots.last().copied()
        {
            self.slots.push(Slot { worst_ms: None, ..last });
        }
        if self.slots.len() <= i {
            self.slots.resize(i + 1, Slot::default());
        }
        self.slots[i] = self.slots[i].join(slot);
    }

    /// The finished timeline, or `None` if nothing was recorded.
    pub fn finish(&self, stutters: StutterLog) -> Option<Timeline> {
        let start = self.start_ms?;
        let col = |f: fn(&Slot) -> Option<f32>, decimals: i32| {
            let k = 10f32.powi(decimals);
            self.slots.iter().map(|s| f(s).map(|v| (v * k).round() / k)).collect()
        };
        Some(Timeline {
            step_s: self.step_s,
            fps: col(|s| s.fps.get(), 1),
            worst_ms: col(|s| s.worst_ms, 1),
            cpu_c: col(|s| s.cpu_c, 0),
            gpu_c: col(|s| s.gpu_c, 0),
            cpu_pct: col(|s| s.cpu_pct.get(), 0),
            gpu_pct: col(|s| s.gpu_pct.get(), 0),
            vram_mb: col(|s| s.vram_mb, 0),
            ram_mb: col(|s| s.ram_mb, 0),
            stutters: stutters.finish(start),
        })
    }
}

/// The stutters of the session so far, keeping the longest when there are very many.
#[derive(Debug, Default)]
pub struct StutterLog {
    items: Vec<(f64, TimelineStutter)>,
}

impl StutterLog {
    /// `t_ms` is Unix time.
    pub fn push(&mut self, t_ms: f64, ms: f32, cause: Option<&StutterCause>) {
        let s = TimelineStutter {
            at_s: 0.0,
            ms: (ms * 10.0).round() / 10.0,
            kind: cause.map(|c| c.kind),
            process: cause.and_then(|c| c.process.clone()),
        };
        self.items.push((t_ms, s));
        // Trimmed only now and then, so a storm of stutters doesn't sort the list for each one.
        if self.items.len() >= MAX_STUTTERS * 2 {
            self.trim();
        }
    }

    fn trim(&mut self) {
        if self.items.len() > MAX_STUTTERS {
            self.items.sort_by(|a, b| b.1.ms.total_cmp(&a.1.ms));
            self.items.truncate(MAX_STUTTERS);
        }
    }

    fn finish(mut self, start_ms: f64) -> Vec<TimelineStutter> {
        self.trim();
        self.items.sort_by(|a, b| a.0.total_cmp(&b.0));
        let at = |t: f64| (((t - start_ms) / 100.0).round() / 10.0).max(0.0) as f32;
        self.items.into_iter().map(|(t, s)| TimelineStutter { at_s: at(t), ..s }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: f64 = 1_000_000.0;

    fn snapshot(at_s: f64, fps: f32) -> Snapshot {
        let mut s = crate::snapshot::SnapshotBuilder::default().build(&Default::default(), &Default::default());
        s.t_ms = START + at_s * 1000.0;
        s.game = Some(crate::model::GameView {
            name: "G".into(),
            exe: "g.exe".into(),
            pid: 1,
            detected_at_ms: START,
            source: crate::games::GameSource::Known,
        });
        s.frames.state = CaptureState::Capturing;
        s.frames.avg_fps = Some(fps);
        s
    }

    #[test]
    fn a_short_session_has_a_point_a_second() {
        let mut b = TimelineBuilder::default();
        for i in 0..60 {
            b.tick(&snapshot(i as f64 + 0.2, 60.0), Some(if i == 30 { 90.04 } else { 17.0 }));
        }
        let t = b.finish(StutterLog::default()).unwrap();
        assert_eq!((t.step_s, t.fps.len(), t.worst_ms.len()), (1, 60, 60));
        assert_eq!((t.fps[5], t.worst_ms[30]), (Some(60.0), Some(90.0)));
    }

    #[test]
    fn a_long_session_doubles_the_step_and_keeps_every_dip() {
        let mut b = TimelineBuilder::default();
        for i in 0..3 * 3600 {
            let worst = if i == 5_001 { 250.0 } else { 17.0 };
            b.tick(&snapshot(i as f64, if i % 2 == 0 { 50.0 } else { 70.0 }), Some(worst));
        }
        let t = b.finish(StutterLog::default()).unwrap();
        assert_eq!(t.step_s, 16);
        assert_eq!(t.fps.len(), 10_800 / 16);
        assert!(t.fps.iter().all(|f| *f == Some(60.0)), "averages of averages stay right");
        assert_eq!(t.worst_ms[5_001 / 16], Some(250.0));
        assert_eq!(t.worst_ms.iter().filter(|w| **w == Some(250.0)).count(), 1);
    }

    #[test]
    fn pauses_and_missed_seconds_are_gaps() {
        let mut b = TimelineBuilder::default();
        b.tick(&snapshot(0.0, 60.0), Some(17.0));
        let mut paused = snapshot(1.0, 60.0);
        paused.frames.state = CaptureState::Paused;
        b.tick(&paused, None);
        // The PC slept until second 4; the first frame after it "took" all that time.
        b.tick(&snapshot(4.0, 58.0), Some(3_500.0));
        let t = b.finish(StutterLog::default()).unwrap();
        assert_eq!(t.fps, [Some(60.0), None, None, None, Some(58.0)]);
        assert_eq!(t.worst_ms, [Some(17.0), None, None, None, None]);
    }

    #[test]
    fn a_tick_that_came_a_little_late_leaves_no_gap() {
        let mut b = TimelineBuilder::default();
        for at in [0.0, 0.99, 2.01, 3.0] {
            b.tick(&snapshot(at, 60.0), Some(17.0));
        }
        let t = b.finish(StutterLog::default()).unwrap();
        assert_eq!(t.fps, [Some(60.0); 4]);
        assert_eq!(t.worst_ms, [Some(17.0), None, Some(17.0), Some(17.0)], "no frame time is made up");
    }

    #[test]
    fn clock_changes_do_no_harm() {
        let mut b = TimelineBuilder::default();
        b.tick(&snapshot(0.0, 60.0), None);
        b.tick(&snapshot(-50.0, 60.0), None);
        b.tick(&snapshot(86_400.0 * 365.0, 60.0), None);
        assert!(b.finish(StutterLog::default()).unwrap().fps.len() <= MAX_POINTS);
        assert!(TimelineBuilder::default().finish(StutterLog::default()).is_none());
    }

    #[test]
    fn the_longest_stutters_are_kept_in_order() {
        let mut log = StutterLog::default();
        let cause = StutterCause { kind: CauseKind::DiskIo, process: Some("a.exe".into()), detail: "long text".into() };
        for i in 0..5_000u32 {
            // Every fifth is long.
            log.push(START + i as f64 * 1000.0, if i % 5 == 0 { 200.0 } else { 50.0 }, Some(&cause));
        }
        let s = log.finish(START);
        assert_eq!(s.len(), MAX_STUTTERS);
        assert!(s.iter().all(|s| s.ms == 200.0) && s.windows(2).all(|w| w[0].at_s < w[1].at_s));
        assert_eq!((s[1].at_s, s[1].kind, s[1].process.as_deref()), (5.0, Some(CauseKind::DiskIo), Some("a.exe")));
    }
}
