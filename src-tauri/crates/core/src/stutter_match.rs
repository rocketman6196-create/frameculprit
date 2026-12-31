//! Gives each stutter its likely cause. A stutter is held back until FrameCulprit's activity samples from after it
//! have arrived (about a second), so its chip on the graph arrives with the cause already on it.

use std::collections::VecDeque;

use crate::activity::{self, Resolution};
use crate::frames::{SlowPart, Stutter};
use crate::model::{CauseCount, CauseKind, StutterCause, StutterMark};

/// A stutter whose cause can't be matched within this long is sent without one.
pub const MATCH_TIMEOUT_MS: f64 = 5_000.0;
/// Merged spikes (see `frames`) closer than this update the stutter still waiting for its cause.
pub const MERGE_MS: f64 = 100.0;
/// How often an ordinary moment is checked (see [`StutterMatcher::ordinary`]).
pub const ORDINARY_EVERY_MS: f64 = 2_000.0;
/// How long ago that moment is, so the frames and samples after it have arrived.
const ORDINARY_LAG_MS: f64 = 3_000.0;
/// No stutter this close to it: what caused one would show up in the check.
const ORDINARY_CLEAR_MS: f64 = 1_500.0;

/// A stutter waiting for activity samples from after it.
#[derive(Debug, Clone)]
struct Waiting {
    mark: StutterMark,
    /// When it happened on the QPC clock, which the activity samples use.
    qpc_ms: f64,
    /// What the frame's own timings say, for when nothing on the PC explains it.
    slow: Option<SlowPart>,
}

/// The cause when nothing on the PC stood out: where in the frame the time went. That isn't why, and the text says so.
fn slow_frame(slow: SlowPart) -> StutterCause {
    let (kind, detail) = match slow {
        SlowPart::Gpu { ms, usual_ms } => (
            CauseKind::GpuFrame,
            format!(
                "Nothing else on the PC stood out. The GPU worked {ms:.0} ms on this frame, usually {usual_ms:.0} ms: a \
                 heavier scene or effect, or full VRAM."
            ),
        ),
        SlowPart::Game { ms, usual_ms } => (
            CauseKind::GameFrame,
            format!(
                "Nothing else on the PC stood out. The game took {ms:.0} ms to prepare this frame, usually {usual_ms:.0} \
                 ms: its own work, or waiting for something it was loading."
            ),
        ),
    };
    StutterCause { kind, process: None, detail }
}

#[derive(Debug, Default)]
pub struct StutterMatcher {
    waiting: Vec<Waiting>,
    /// Matched causes by capture time, for the summary of the last 60 seconds.
    causes: VecDeque<(f64, StutterCause)>,
    /// When the latest stutters were, on the QPC clock.
    recent: VecDeque<f64>,
    /// When the next ordinary moment is due; `None` until the capture has run for a moment.
    next_ordinary: Option<f64>,
}

impl StutterMatcher {
    /// A new capture: nothing carries over.
    pub fn clear(&mut self) {
        self.waiting.clear();
        self.causes.clear();
        self.recent.clear();
        self.next_ordinary = None;
    }

    /// After each frame. `started` is a stutter that frame began; otherwise `last` is the newest stutter, which a
    /// merged spike may have just replaced with a worse frame, and the one still waiting is kept in step with it.
    /// `offset` is QPC ms minus capture ms.
    pub fn on_frame(&mut self, started: Option<Stutter>, last: Option<Stutter>, offset: f64) {
        let mark = |s: Stutter| StutterMark { t_ms: s.t_ms, ms: s.ms, median_ms: s.median_ms, cause: None };
        if let Some(st) = started {
            self.recent.push_back(st.t_ms + offset);
            self.waiting.push(Waiting { mark: mark(st), qpc_ms: st.t_ms + offset, slow: st.slow });
        } else if let Some(last) = last
            && let Some(w) = self.waiting.last_mut().filter(|w| (last.t_ms - w.mark.t_ms).abs() < MERGE_MS)
        {
            w.mark = mark(last);
            w.qpc_ms = last.t_ms + offset;
            w.slow = last.slow;
        }
    }

    /// The stutters that are ready: those `explain` has a cause for, and those that waited too long or have no
    /// samples to match (sent without a cause). The rest keep waiting. `now` is on the QPC clock.
    pub fn resolve(&mut self, now: f64, explain: impl Fn(f64) -> Resolution) -> Vec<StutterMark> {
        let mut ready = Vec::new();
        let mut still = Vec::new();
        for w in std::mem::take(&mut self.waiting) {
            let cause = match explain(w.qpc_ms) {
                Resolution::Pending if now - w.qpc_ms < MATCH_TIMEOUT_MS => {
                    still.push(w);
                    continue;
                }
                Resolution::Cause(c) if c.kind == CauseKind::Unknown => Some(w.slow.map_or(c, slow_frame)),
                Resolution::Cause(c) => Some(c),
                Resolution::Pending | Resolution::NoData => None,
            };
            if let Some(c) = &cause {
                self.causes.push_back((w.mark.t_ms, c.clone()));
            }
            ready.push(StutterMark { cause, ..w.mark });
        }
        self.waiting = still;
        ready
    }

    /// What the same check finds at a moment without a stutter, every two seconds. An app that is busy half the time is
    /// also busy during half the stutters without causing any; this is what tells it apart from a real culprit.
    /// `None` when no check is due or the moment is too close to a stutter.
    pub fn ordinary(&mut self, now: f64, explain: impl Fn(f64) -> Resolution) -> Option<StutterCause> {
        let due = *self.next_ordinary.get_or_insert(now + ORDINARY_LAG_MS + ORDINARY_CLEAR_MS);
        if now < due {
            return None;
        }
        self.next_ordinary = Some(now + ORDINARY_EVERY_MS);
        let t = now - ORDINARY_LAG_MS;
        while self.recent.front().is_some_and(|s| *s < t - ORDINARY_CLEAR_MS) {
            self.recent.pop_front();
        }
        if self.recent.iter().any(|s| (s - t).abs() <= ORDINARY_CLEAR_MS) {
            return None;
        }
        match explain(t) {
            Resolution::Cause(c) => Some(c),
            Resolution::Pending | Resolution::NoData => None,
        }
    }

    /// The stutters still waiting, without a cause: the session is over.
    pub fn take_waiting(&mut self) -> Vec<StutterMark> {
        std::mem::take(&mut self.waiting).into_iter().map(|w| w.mark).collect()
    }

    /// Forgets causes from before `since` (capture ms).
    pub fn prune(&mut self, since: f64) {
        while self.causes.front().is_some_and(|(t, _)| *t < since) {
            self.causes.pop_front();
        }
    }

    /// How often each cause came up since `since` (capture ms).
    pub fn summary(&self, since: f64) -> Vec<CauseCount> {
        activity::summarize(self.causes.iter().filter(|(t, _)| *t >= since).map(|(_, c)| c))
    }
}

/// QPC ms minus capture ms for a frame. Exact when PresentMon writes QPC times (`qpc_ms`). Without them a frame
/// can't arrive before it happened, so the smallest arrival-minus-capture time seen so far is the best estimate.
pub fn qpc_offset(qpc_ms: Option<f64>, time_ms: f64, arrived_qpc_ms: f64, previous: Option<f64>) -> f64 {
    match qpc_ms {
        Some(q) => q - time_ms,
        None => {
            let est = arrived_qpc_ms - time_ms;
            previous.map_or(est, |o| o.min(est))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stutter(t_ms: f64, ms: f32) -> Stutter {
        Stutter { t_ms, ms, median_ms: 16.7, slow: None }
    }

    #[test]
    fn ordinary_moments_keep_clear_of_stutters() {
        let busy = |_: f64| Resolution::Cause(cause(CauseKind::BackgroundApp));
        let mut m = StutterMatcher::default();
        assert!(m.ordinary(10_000.0, busy).is_none(), "the capture has only just started");
        assert!(m.ordinary(14_000.0, busy).is_none());
        assert!(m.ordinary(14_500.0, busy).is_some());
        assert!(m.ordinary(15_000.0, busy).is_none(), "one every two seconds");

        // At 16.5 s the moment checked is 13.5 s; a stutter at 14.8 s is too close, and at 18.5 s it no longer is.
        m.on_frame(Some(stutter(14_800.0, 90.0)), None, 0.0);
        assert!(m.ordinary(16_500.0, busy).is_none());
        assert!(m.ordinary(18_500.0, busy).is_none());
        assert!(m.ordinary(20_500.0, busy).is_some());
        assert!(m.ordinary(22_500.0, |_| Resolution::NoData).is_none());
        m.clear();
        assert!(m.ordinary(30_000.0, busy).is_none(), "a new capture starts over");
    }

    fn cause(kind: CauseKind) -> StutterCause {
        StutterCause { kind, process: Some("steam.exe".into()), detail: String::new() }
    }

    #[test]
    fn a_stutter_waits_for_its_cause_then_arrives_with_it() {
        let mut m = StutterMatcher::default();
        // Capture time 1000 ms is QPC 51 000 ms.
        m.on_frame(Some(stutter(1_000.0, 80.0)), None, 50_000.0);
        assert!(m.resolve(51_200.0, |_| Resolution::Pending).is_empty(), "samples from after it aren't in yet");
        let ready = m.resolve(52_000.0, |at| {
            assert_eq!(at, 51_000.0, "asked about the stutter's QPC time");
            Resolution::Cause(cause(CauseKind::DiskIo))
        });
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].t_ms, 1_000.0, "the mark stays in capture time");
        assert_eq!(ready[0].cause.as_ref().map(|c| c.kind), Some(CauseKind::DiskIo));
        assert!(m.resolve(53_000.0, |_| panic!("nothing left to ask about")).is_empty());
        assert_eq!(
            m.summary(0.0),
            vec![CauseCount { kind: CauseKind::DiskIo, process: Some("steam.exe".into()), count: 1 }]
        );
    }

    #[test]
    fn a_stutter_goes_without_a_cause_after_waiting_too_long_or_with_no_samples() {
        let mut m = StutterMatcher::default();
        m.on_frame(Some(stutter(0.0, 50.0)), None, 0.0);
        assert!(m.resolve(MATCH_TIMEOUT_MS - 1.0, |_| Resolution::Pending).is_empty());
        let ready = m.resolve(MATCH_TIMEOUT_MS, |_| Resolution::Pending);
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].cause, None);

        m.on_frame(Some(stutter(10.0, 50.0)), None, 0.0);
        assert_eq!(m.resolve(20.0, |_| Resolution::NoData)[0].cause, None, "the sampler wasn't running");
        assert!(m.summary(0.0).is_empty(), "stutters without a cause aren't counted as causes");
    }

    #[test]
    fn the_frames_own_timings_are_used_only_when_nothing_on_the_pc_explains_it() {
        let gpu = Stutter { slow: Some(SlowPart::Gpu { ms: 61.0, usual_ms: 9.0 }), ..stutter(0.0, 70.0) };
        let game = Stutter { slow: Some(SlowPart::Game { ms: 66.0, usual_ms: 7.0 }), ..stutter(0.0, 70.0) };
        let resolve = |s: Stutter, r: Resolution| {
            let mut m = StutterMatcher::default();
            m.on_frame(Some(s), None, 0.0);
            m.resolve(2_000.0, |_| r.clone())[0].cause.clone()
        };
        let unknown = Resolution::Cause(cause(CauseKind::Unknown));
        let c = resolve(gpu, unknown.clone()).unwrap();
        assert_eq!((c.kind, c.process), (CauseKind::GpuFrame, None));
        assert!(c.detail.contains("61 ms on this frame, usually 9 ms"), "{}", c.detail);
        assert_eq!(resolve(game, unknown.clone()).unwrap().kind, CauseKind::GameFrame);
        assert_eq!(resolve(stutter(0.0, 70.0), unknown).unwrap().kind, CauseKind::Unknown);
        assert_eq!(resolve(gpu, Resolution::Cause(cause(CauseKind::DiskIo))).unwrap().kind, CauseKind::DiskIo);
        assert_eq!(resolve(gpu, Resolution::NoData), None, "the PC wasn't checked, so nothing can be ruled out");
    }

    #[test]
    fn a_merged_spike_updates_the_stutter_still_waiting() {
        let mut m = StutterMatcher::default();
        m.on_frame(Some(stutter(1_000.0, 40.0)), None, 0.0);
        // A worse frame 30 ms later replaced it in the frame window.
        m.on_frame(None, Some(stutter(1_030.0, 90.0)), 0.0);
        // A stutter far away is a different one and doesn't touch it.
        m.on_frame(None, Some(stutter(1_500.0, 70.0)), 0.0);
        let ready = m.resolve(10_000.0, |_| Resolution::NoData);
        assert_eq!(ready.len(), 1);
        assert_eq!((ready[0].t_ms, ready[0].ms), (1_030.0, 90.0));
    }

    #[test]
    fn the_summary_covers_only_the_last_minute() {
        let mut m = StutterMatcher::default();
        for t in [0.0, 30_000.0, 70_000.0] {
            m.on_frame(Some(stutter(t, 50.0)), None, 0.0);
        }
        m.resolve(100_000.0, |_| Resolution::Cause(cause(CauseKind::BackgroundApp)));
        assert_eq!(m.summary(10_000.0)[0].count, 2);
        m.prune(10_000.0);
        assert_eq!(m.summary(0.0)[0].count, 2, "the oldest is gone");
    }

    #[test]
    fn qpc_offset_is_exact_with_qpc_times_and_otherwise_the_smallest_delay_seen() {
        assert_eq!(qpc_offset(Some(5_100.0), 100.0, 9_999.0, Some(1.0)), 5_000.0);
        assert_eq!(qpc_offset(None, 100.0, 5_150.0, None), 5_050.0);
        assert_eq!(qpc_offset(None, 200.0, 5_220.0, Some(5_050.0)), 5_020.0, "a quicker arrival is a better estimate");
        assert_eq!(qpc_offset(None, 300.0, 5_400.0, Some(5_020.0)), 5_020.0, "a slower one isn't");
    }
}
