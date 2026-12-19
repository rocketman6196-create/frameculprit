//! Gives each stutter its likely cause. A stutter is held back until FrameCulprit's activity samples from after it
//! have arrived (about a second), so its chip on the graph arrives with the cause already on it.

use std::collections::VecDeque;

use crate::activity::{self, Resolution};
use crate::frames::Stutter;
use crate::model::{CauseCount, StutterCause, StutterMark};

/// A stutter whose cause can't be matched within this long is sent without one.
pub const MATCH_TIMEOUT_MS: f64 = 5_000.0;
/// Merged spikes (see `frames`) closer than this update the stutter still waiting for its cause.
pub const MERGE_MS: f64 = 100.0;

/// A stutter waiting for activity samples from after it.
#[derive(Debug, Clone)]
struct Waiting {
    mark: StutterMark,
    /// When it happened on the QPC clock, which the activity samples use.
    qpc_ms: f64,
}

#[derive(Debug, Default)]
pub struct StutterMatcher {
    waiting: Vec<Waiting>,
    /// Matched causes by capture time, for the summary of the last 60 seconds.
    causes: VecDeque<(f64, StutterCause)>,
}

impl StutterMatcher {
    /// A new capture: nothing carries over.
    pub fn clear(&mut self) {
        self.waiting.clear();
        self.causes.clear();
    }

    /// After each frame. `started` is a stutter that frame began; otherwise `last` is the newest stutter, which a
    /// merged spike may have just replaced with a worse frame, and the one still waiting is kept in step with it.
    /// `offset` is QPC ms minus capture ms.
    pub fn on_frame(&mut self, started: Option<Stutter>, last: Option<Stutter>, offset: f64) {
        let mark = |s: Stutter| StutterMark { t_ms: s.t_ms, ms: s.ms, median_ms: s.median_ms, cause: None };
        if let Some(st) = started {
            self.waiting.push(Waiting { mark: mark(st), qpc_ms: st.t_ms + offset });
        } else if let Some(last) = last
            && let Some(w) = self.waiting.last_mut().filter(|w| (last.t_ms - w.mark.t_ms).abs() < MERGE_MS)
        {
            w.mark = mark(last);
            w.qpc_ms = last.t_ms + offset;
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
    use crate::model::CauseKind;

    fn stutter(t_ms: f64, ms: f32) -> Stutter {
        Stutter { t_ms, ms, median_ms: 16.7 }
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
