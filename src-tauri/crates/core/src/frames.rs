//! Rolling frame statistics: average FPS, 1% / 0.1% lows, stutter spikes and FPS-cap detection.
//!
//! All times are in PresentMon's capture timebase (ms since that capture started).

use std::collections::VecDeque;

use crate::presentmon::{FrameRecord, PresentMode};

/// How far back lows and the graph look.
pub const WINDOW_MS: f64 = 60_000.0;
/// Average FPS and frame time cover the last few seconds so the big number reacts quickly but doesn't flicker.
pub const AVG_WINDOW_MS: f64 = 3_000.0;
/// A frame counts as a stutter when it takes this many times the recent median...
pub const STUTTER_RATIO: f32 = 2.5;
/// ...and at least this much longer in absolute terms, so 1.5 ms → 4 ms at 600 FPS isn't flagged.
pub const STUTTER_MIN_EXTRA_MS: f32 = 4.0;
/// The bottleneck engine looks at stutters in this recent window.
pub const RECENT_MS: f64 = 10_000.0;
/// Spikes closer together than this are one stutter.
const STUTTER_MERGE_MS: f64 = 100.0;
/// Frames used for the running median.
const MEDIAN_FRAMES: usize = 120;
/// A slow part of a frame explains a stutter when it makes up at least this share of the extra time.
const SLOW_PART_SHARE: f32 = 0.5;
/// The GPU works on a frame after the CPU did, so its slow frame can hold up one of the next two.
const GPU_LAG_FRAMES: usize = 2;
/// Frames needed before the median (and therefore stutter detection) is trusted.
const MEDIAN_MIN_FRAMES: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub t_ms: f64,
    pub ms: f32,
    pub cpu_busy_ms: Option<f32>,
    pub gpu_busy_ms: Option<f32>,
    pub displayed: bool,
    /// Pictures this frame put on the screen: 1, or more when it stands for a rendered frame with the ones Frame
    /// Generation added to it (see [`crate::framegen`]).
    pub shown: u32,
    /// Frames the game handed to Windows for it, on screen or not.
    pub sent: u32,
}

impl Frame {
    pub fn new(t_ms: f64, ms: f32) -> Self {
        Self { t_ms, ms, cpu_busy_ms: None, gpu_busy_ms: None, displayed: true, shown: 1, sent: 1 }
    }

    /// Pictures on the screen, 0 for a frame that never got there. (On its own such a frame still counts as one in
    /// the FPS, as in every FPS counter.)
    pub(crate) fn shown_or_zero(&self) -> u32 {
        if self.displayed { self.shown } else { 0 }
    }
}

impl From<&FrameRecord> for Frame {
    fn from(r: &FrameRecord) -> Self {
        Self {
            cpu_busy_ms: r.cpu_busy_ms.map(|v| v as f32),
            gpu_busy_ms: r.gpu_busy_ms.map(|v| v as f32),
            displayed: r.displayed,
            ..Self::new(r.time_ms, r.frame_ms as f32)
        }
    }
}

/// PresentMon's frame times add up to the time that passed, but a row's own timestamp is sometimes far off. One such
/// row would throw everything older than a minute out of the window, so a timestamp that contradicts the frame times
/// is replaced by theirs.
#[derive(Debug, Default)]
pub struct CaptureClock {
    last: Option<f64>,
    /// Timestamps in a row that didn't fit, and where the latest of them was.
    strays: u32,
    stray_at: f64,
}

impl CaptureClock {
    /// How far a timestamp may be from the one before plus the frame time.
    const SLACK_MS: f64 = 2_000.0;
    /// After this many that agree with each other, they are right and we were wrong.
    const AGREE: u32 = 20;

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The time to use for a frame stamped `t_ms` that took `ms`.
    pub fn settle(&mut self, t_ms: f64, ms: f64) -> f64 {
        let Some(last) = self.last else {
            self.last = Some(t_ms);
            return t_ms;
        };
        let fits = |from: f64| (t_ms - (from + ms)).abs() <= Self::SLACK_MS;
        let t = if fits(last) {
            self.strays = 0;
            t_ms
        } else {
            self.strays = if self.strays > 0 && fits(self.stray_at) { self.strays + 1 } else { 1 };
            self.stray_at = t_ms;
            if self.strays >= Self::AGREE {
                self.strays = 0;
                t_ms
            } else {
                last + ms
            }
        };
        self.last = Some(t);
        t
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stutter {
    pub t_ms: f64,
    pub ms: f32,
    pub median_ms: f32,
    /// Where most of the extra time went, when the frame's own timings show it.
    pub slow: Option<SlowPart>,
}

/// The part of a frame that took much longer than usual.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlowPart {
    /// The GPU's work on the frame.
    Gpu { ms: f32, usual_ms: f32 },
    /// Everything between the start of the frame and the game handing it to Windows, waiting included.
    Game { ms: f32, usual_ms: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrameStats {
    /// Frames on the screen a second, generated ones included.
    pub avg_fps: f32,
    /// Frames the game rendered a second, when Frame Generation adds others.
    pub rendered_fps: Option<f32>,
    /// With Frame Generation: frames sent a second that never reached the screen. Not part of `avg_fps`.
    pub hidden_fps: Option<f32>,
    /// Average time of a rendered frame.
    pub frame_time_ms: f32,
    /// FPS at the 99th-percentile frame time over the last 60 s.
    pub low1_fps: Option<f32>,
    /// FPS at the 99.9th-percentile frame time. Needs at least 1000 frames to mean anything.
    pub low01_fps: Option<f32>,
    /// Detected frame-rate cap (limiter or V-Sync), if frame times sit tightly on one value with GPU headroom.
    pub cap_fps: Option<f32>,
    /// GPU busy time as a share of frame time over the average window.
    pub gpu_busy_pct: Option<f32>,
    /// CPU busy time (frame start to present) as a share of frame time. Near 100% means the game's CPU work sets
    /// the frame rate.
    pub cpu_busy_pct: Option<f32>,
    pub stutters: u32,
    /// Stutters in the last [`RECENT_MS`].
    pub recent_stutters: u32,
    pub frames: u32,
}

#[derive(Debug, Default)]
pub struct FrameWindow {
    frames: VecDeque<Frame>,
    recent: VecDeque<f32>,
    stutters: VecDeque<Stutter>,
    present_mode: Option<PresentMode>,
    scratch: Vec<f32>,
}

impl FrameWindow {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn present_mode(&self) -> Option<PresentMode> {
        self.present_mode
    }

    pub fn latest_t(&self) -> Option<f64> {
        self.frames.back().map(|f| f.t_ms)
    }

    /// Adds a frame. Returns a stutter when this frame starts a new one.
    pub fn push(&mut self, frame: Frame, mode: PresentMode) -> Option<Stutter> {
        if mode != PresentMode::Unknown {
            self.present_mode = Some(mode);
        }

        let stutter = self.check_stutter(&frame);

        self.recent.push_back(frame.ms);
        if self.recent.len() > MEDIAN_FRAMES {
            self.recent.pop_front();
        }
        self.frames.push_back(frame);
        let cutoff = frame.t_ms - WINDOW_MS;
        while self.frames.front().is_some_and(|f| f.t_ms < cutoff) {
            self.frames.pop_front();
        }
        while self.stutters.front().is_some_and(|s| s.t_ms < cutoff) {
            self.stutters.pop_front();
        }
        stutter
    }

    fn check_stutter(&mut self, frame: &Frame) -> Option<Stutter> {
        if self.recent.len() < MEDIAN_FRAMES.min(MEDIAN_MIN_FRAMES) {
            return None;
        }
        let median = median(self.recent.iter().copied(), &mut self.scratch)?;
        if frame.ms < median * STUTTER_RATIO || frame.ms - median < STUTTER_MIN_EXTRA_MS {
            return None;
        }

        let slow = self.slow_part(frame, frame.ms - median);
        let s = Stutter { t_ms: frame.t_ms, ms: frame.ms, median_ms: median, slow };
        if let Some(last) = self.stutters.back_mut()
            && s.t_ms - last.t_ms < STUTTER_MERGE_MS
        {
            if s.ms > last.ms {
                *last = s;
            }
            return None;
        }
        self.stutters.push_back(s);
        Some(s)
    }

    /// Which part of a slow frame took the extra time. The GPU is asked first: a game that waits for it can look busy
    /// itself, but not the other way round.
    fn slow_part(&mut self, frame: &Frame, extra_ms: f32) -> Option<SlowPart> {
        let recent = || self.frames.iter().rev().take(MEDIAN_FRAMES);
        let explains = |ms: f32, usual: f32| ms - usual >= extra_ms * SLOW_PART_SHARE;

        let gpu = recent().take(GPU_LAG_FRAMES).filter_map(|f| f.gpu_busy_ms).chain(frame.gpu_busy_ms).reduce(f32::max);
        let usual = median(recent().filter_map(|f| f.gpu_busy_ms), &mut self.scratch);
        if let (Some(ms), Some(usual_ms)) = (gpu, usual)
            && explains(ms, usual_ms)
        {
            return Some(SlowPart::Gpu { ms, usual_ms });
        }
        let usual_ms = median(recent().filter_map(|f| f.cpu_busy_ms), &mut self.scratch)?;
        let ms = frame.cpu_busy_ms?;
        explains(ms, usual_ms).then_some(SlowPart::Game { ms, usual_ms })
    }

    pub fn stutters(&self) -> impl DoubleEndedIterator<Item = &Stutter> {
        self.stutters.iter()
    }

    /// Statistics as of the newest frame, or `None` before any frames arrived.
    pub fn stats(&mut self) -> Option<FrameStats> {
        let latest = self.latest_t()?;

        let avg_from = latest - AVG_WINDOW_MS;
        let (mut n, mut sum, mut shown, mut sent) = (0u32, 0f64, 0u32, 0u32);
        let (mut gpu_sum, mut gpu_frames_sum, mut cpu_sum, mut cpu_frames_sum) = (0f64, 0f64, 0f64, 0f64);
        for f in self.frames.iter().rev().take_while(|f| f.t_ms >= avg_from) {
            n += 1;
            sum += f.ms as f64;
            shown += f.shown.max(1);
            sent += f.sent;
            if let Some(g) = f.gpu_busy_ms {
                gpu_sum += g as f64;
                gpu_frames_sum += f.ms as f64;
            }
            if let Some(c) = f.cpu_busy_ms {
                cpu_sum += c as f64;
                cpu_frames_sum += f.ms as f64;
            }
        }
        if n == 0 || sum <= 0.0 {
            return None;
        }
        let per_second = |count: u32| (count as f64 * 1000.0 / sum) as f32;
        let generated = sent > n;

        self.scratch.clear();
        self.scratch.extend(self.frames.iter().map(|f| f.ms));
        let total = self.scratch.len();
        let low1_fps = (total >= 100).then(|| 1000.0 / percentile(&mut self.scratch, 0.99));
        let low01_fps = (total >= 1000).then(|| 1000.0 / percentile(&mut self.scratch, 0.999));

        let gpu_busy_pct = (gpu_frames_sum > 0.0).then(|| (gpu_sum / gpu_frames_sum * 100.0).min(100.0) as f32);
        let cpu_busy_pct = (cpu_frames_sum > 0.0).then(|| (cpu_sum / cpu_frames_sum * 100.0).min(100.0) as f32);
        let recent_from = latest - RECENT_MS;

        Some(FrameStats {
            avg_fps: per_second(shown),
            rendered_fps: generated.then(|| per_second(n)),
            hidden_fps: generated.then(|| per_second(sent.saturating_sub(shown))),
            frame_time_ms: (sum / n as f64) as f32,
            low1_fps,
            low01_fps,
            // The cap applies to what's on screen, so it's given in the same terms as `avg_fps`.
            cap_fps: self.detect_cap(latest).map(|cap| (cap * shown as f32 / n as f32).round()),
            gpu_busy_pct,
            cpu_busy_pct,
            stutters: self.stutters.len() as u32,
            recent_stutters: self.stutters.iter().filter(|s| s.t_ms >= recent_from).count() as u32,
            frames: total as u32,
        })
    }

    /// A cap shows up as frame times pinned to one value while the GPU still has time to spare. (A game that's
    /// steadily GPU-bound is just as consistent, but its GPU is busy for nearly the whole frame.)
    fn detect_cap(&mut self, latest: f64) -> Option<f32> {
        const WINDOW: f64 = 5_000.0;
        const TOLERANCE: f32 = 0.05;
        const SHARE: f32 = 0.9;
        const GPU_HEADROOM: f32 = 0.8;

        self.scratch.clear();
        let (mut gpu, mut frame) = (0f64, 0f64);
        for f in self.frames.iter().rev().take_while(|f| f.t_ms >= latest - WINDOW) {
            self.scratch.push(f.ms);
            if let Some(g) = f.gpu_busy_ms {
                gpu += g as f64;
                frame += f.ms as f64;
            }
        }
        if self.scratch.len() < 50 {
            return None;
        }
        let n = self.scratch.len();
        let m = median_in_place(&mut self.scratch)?;
        let within = self.scratch.iter().filter(|v| (**v - m).abs() <= m * TOLERANCE).count();
        let steady = within as f32 >= n as f32 * SHARE;
        let gpu_headroom = frame > 0.0 && (gpu / frame) < GPU_HEADROOM as f64;
        (steady && gpu_headroom).then(|| (1000.0 / m).round())
    }
}

/// The 0.1% low is shown in the warning color when it's below half the average: hitches that big are felt.
pub const LOW01_WARN_RATIO: f32 = 0.5;

/// What the Frames card shows for a capture state and its latest statistics.
pub fn view(
    state: crate::model::CaptureState,
    message: Option<String>,
    stats: Option<FrameStats>,
    present_mode: Option<PresentMode>,
    stutter_causes: Vec<crate::model::CauseCount>,
) -> crate::model::FramesView {
    use crate::model::{CaptureState, FramesView};
    let Some(s) = stats.filter(|_| matches!(state, CaptureState::Capturing | CaptureState::Paused)) else {
        return FramesView { present_mode, ..FramesView::empty(state, message) };
    };
    FramesView {
        state,
        message,
        avg_fps: Some(s.avg_fps),
        rendered_fps: s.rendered_fps,
        generated_fps: s.rendered_fps.map(|r| (s.avg_fps - r).max(0.0)),
        hidden_fps: s.hidden_fps,
        frame_time_ms: Some(s.frame_time_ms),
        low1_fps: s.low1_fps,
        low01_fps: s.low01_fps,
        // The lows are of rendered frames, so they're held against the rendered rate.
        low01_warn: s.low01_fps.is_some_and(|l| l < s.rendered_fps.unwrap_or(s.avg_fps) * LOW01_WARN_RATIO),
        cap_fps: s.cap_fps,
        present_mode,
        stutters: s.stutters,
        recent_stutters: s.recent_stutters,
        stutter_causes,
        gpu_busy_pct: s.gpu_busy_pct,
        cpu_busy_pct: s.cpu_busy_pct,
    }
}

fn median(values: impl Iterator<Item = f32>, scratch: &mut Vec<f32>) -> Option<f32> {
    scratch.clear();
    scratch.extend(values);
    median_in_place(scratch)
}

fn median_in_place(v: &mut [f32]) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    let mid = v.len() / 2;
    let (_, m, _) = v.select_nth_unstable_by(mid, f32::total_cmp);
    Some(*m)
}

/// Nearest-rank percentile (0..1) of frame times; reorders `v`.
fn percentile(v: &mut [f32], p: f64) -> f32 {
    let rank = ((p * v.len() as f64).ceil() as usize).clamp(1, v.len()) - 1;
    let (_, x, _) = v.select_nth_unstable_by(rank, f32::total_cmp);
    *x
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentmon::CsvSchema;

    fn frame(t: f64, ms: f32, gpu: f32) -> Frame {
        Frame { gpu_busy_ms: Some(gpu), ..Frame::new(t, ms) }
    }

    /// Feeds `count` frames of `ms` each; returns the time after the last frame.
    fn feed(w: &mut FrameWindow, start: f64, count: usize, ms: f32, gpu: f32) -> f64 {
        let mut t = start;
        for _ in 0..count {
            t += ms as f64;
            w.push(frame(t, ms, gpu), PresentMode::IndependentFlip);
        }
        t
    }

    #[test]
    fn steady_frames_give_exact_fps_and_lows() {
        let mut w = FrameWindow::default();
        feed(&mut w, 0.0, 1200, 5.0, 4.9); // 200 FPS, GPU-bound
        let s = w.stats().unwrap();
        assert!((s.avg_fps - 200.0).abs() < 0.01);
        assert!((s.frame_time_ms - 5.0).abs() < 0.01);
        assert_eq!(s.low1_fps, Some(200.0));
        assert_eq!(s.low01_fps, Some(200.0));
        assert_eq!(s.stutters, 0);
        assert_eq!(s.cap_fps, None, "GPU busy 98% of the frame is GPU-bound, not capped");
    }

    #[test]
    fn lows_reflect_the_slowest_frames() {
        let mut w = FrameWindow::default();
        let mut t = 0.0;
        // 980 frames at 4 ms and 20 slow frames at 20 ms: the slowest 1% are all 20 ms frames.
        for i in 0..1000 {
            let ms = if i % 50 == 40 { 20.0 } else { 4.0 };
            t += ms as f64;
            w.push(frame(t, ms, 3.9), PresentMode::IndependentFlip);
        }
        let s = w.stats().unwrap();
        assert_eq!(s.low1_fps, Some(50.0));
        assert_eq!(s.low01_fps, Some(50.0));
        assert_eq!(s.stutters, 20);
    }

    #[test]
    fn too_few_frames_means_no_lows() {
        let mut w = FrameWindow::default();
        feed(&mut w, 0.0, 99, 10.0, 5.0);
        let s = w.stats().unwrap();
        assert_eq!(s.low1_fps, None);
        assert_eq!(s.low01_fps, None);
        feed(&mut w, 990.0, 1, 10.0, 5.0);
        let s = w.stats().unwrap();
        assert!(s.low1_fps.is_some());
        assert_eq!(s.low01_fps, None, "0.1% low needs 1000 frames");
    }

    #[test]
    fn a_stutter_says_which_part_of_the_frame_was_slow() {
        // 200 frames of 10 ms (GPU 8 ms, game 6 ms), then the frames given as (frame, GPU, game); the last stutters.
        let slow = |tail: &[(f32, f32, f32)]| {
            let mut w = FrameWindow::default();
            let mut t = 0.0;
            let mut last = None;
            for (ms, gpu, cpu) in std::iter::repeat_n(&(10.0, 8.0, 6.0), 200).chain(tail) {
                t += *ms as f64;
                let f = Frame { cpu_busy_ms: Some(*cpu), ..frame(t, *ms, *gpu) };
                last = w.push(f, PresentMode::IndependentFlip);
            }
            last.expect("the last frame stutters").slow
        };
        assert_eq!(slow(&[(60.0, 55.0, 6.0)]), Some(SlowPart::Gpu { ms: 55.0, usual_ms: 8.0 }));
        assert_eq!(slow(&[(60.0, 8.0, 58.0)]), Some(SlowPart::Game { ms: 58.0, usual_ms: 6.0 }));
        assert_eq!(
            slow(&[(10.0, 55.0, 6.0), (10.0, 8.0, 6.0), (60.0, 8.0, 58.0)]),
            Some(SlowPart::Gpu { ms: 55.0, usual_ms: 8.0 }),
            "the GPU's slow frame came two earlier and the game waited for it"
        );
        assert_eq!(slow(&[(60.0, 12.0, 12.0)]), None, "neither took half of the extra time");
    }

    #[test]
    fn no_timings_means_no_slow_part() {
        let mut w = FrameWindow::default();
        for i in 0..200 {
            w.push(Frame::new(i as f64 * 10.0, 10.0), PresentMode::IndependentFlip);
        }
        let s = w.push(Frame::new(2_060.0, 60.0), PresentMode::IndependentFlip).expect("a stutter");
        assert_eq!(s.slow, None);
    }

    #[test]
    fn stutter_needs_ratio_and_absolute_gap() {
        let mut w = FrameWindow::default();
        let t = feed(&mut w, 0.0, 200, 2.0, 1.0);
        // 2.6x the median but only 3.2 ms longer: not a stutter at 500 FPS.
        assert!(w.push(frame(t + 5.2, 5.2, 1.0), PresentMode::IndependentFlip).is_none());
        // 3x the median and 4+ ms longer: a stutter.
        let s = w.push(frame(t + 20.0, 14.8, 1.0), PresentMode::IndependentFlip).unwrap();
        assert_eq!(s.ms, 14.8);
        assert_eq!(s.median_ms, 2.0);
    }

    #[test]
    fn counts_recent_stutters_and_cpu_busy_share() {
        let mut w = FrameWindow::default();
        let mut t = feed(&mut w, 0.0, 200, 5.0, 4.0);
        w.push(frame(t + 30.0, 30.0, 4.0), PresentMode::Composed); // will be > 10 s old
        t = feed(&mut w, t + 30.0, 2400, 5.0, 4.0); // 12 s
        w.push(frame(t + 30.0, 30.0, 4.0), PresentMode::Composed);
        t = feed(&mut w, t + 30.0, 10, 5.0, 4.0);
        let mut f = frame(t + 5.0, 5.0, 4.0);
        f.cpu_busy_ms = Some(4.5);
        w.push(f, PresentMode::Composed);
        let s = w.stats().unwrap();
        assert_eq!(s.stutters, 2);
        assert_eq!(s.recent_stutters, 1);
        assert_eq!(s.cpu_busy_pct, Some(90.0), "only frames that report CPU busy count");
    }

    #[test]
    fn a_wrong_timestamp_does_not_empty_the_window() {
        let mut clock = CaptureClock::default();
        let mut w = FrameWindow::default();
        let mut t = 0.0;
        for i in 0..2000 {
            t += 10.0;
            // Every 50th row is stamped hours ahead, or back at zero.
            let stamp = match i % 100 {
                30 => t + 1e7,
                80 => 0.0,
                _ => t,
            };
            w.push(frame(clock.settle(stamp, 10.0), 10.0, 9.9), PresentMode::IndependentFlip);
        }
        assert_eq!(w.stats().unwrap().frames, 2000);
        assert!((w.latest_t().unwrap() - t).abs() < 0.01);
    }

    #[test]
    fn the_clock_follows_long_pauses_and_a_lasting_jump() {
        let mut clock = CaptureClock::default();
        assert_eq!(clock.settle(500.0, 10.0), 500.0);
        assert_eq!(clock.settle(300_500.0, 300_000.0), 300_500.0, "minimised for five minutes");
        let mut t = 900_000.0;
        for _ in 0..30 {
            t += 10.0;
            clock.settle(t, 10.0);
        }
        assert_eq!(clock.settle(t + 10.0, 10.0), t + 10.0, "followed once it stays there");
    }

    #[test]
    fn nearby_spikes_merge_into_one_stutter() {
        let mut w = FrameWindow::default();
        let t = feed(&mut w, 0.0, 200, 5.0, 4.0);
        assert!(w.push(frame(t + 30.0, 30.0, 4.0), PresentMode::Composed).is_some());
        assert!(w.push(frame(t + 70.0, 40.0, 4.0), PresentMode::Composed).is_none());
        let s = w.stats().unwrap();
        assert_eq!(s.stutters, 1);
        assert_eq!(w.stutters().next().unwrap().ms, 40.0, "the merged stutter keeps the worst spike");
    }

    #[test]
    fn old_frames_and_stutters_leave_the_window() {
        let mut w = FrameWindow::default();
        let t = feed(&mut w, 0.0, 200, 5.0, 4.0);
        w.push(frame(t + 30.0, 30.0, 4.0), PresentMode::Composed);
        feed(&mut w, t + 30.0, 13_000, 5.0, 4.0); // 65 s later
        let s = w.stats().unwrap();
        assert_eq!(s.stutters, 0);
        assert!(s.frames <= 12_001);
    }

    #[test]
    fn detects_a_cap_when_the_gpu_has_headroom() {
        let mut w = FrameWindow::default();
        let mut t = 0.0;
        for i in 0..1000 {
            let ms = [4.20, 4.22, 4.24][i % 3]; // ~237 FPS with tiny jitter
            t += ms as f64;
            w.push(frame(t, ms, 2.5), PresentMode::IndependentFlip);
        }
        assert_eq!(w.stats().unwrap().cap_fps, Some(237.0));
    }

    #[test]
    fn uneven_frame_times_are_not_a_cap() {
        let mut w = FrameWindow::default();
        let mut t = 0.0;
        for i in 0..1000 {
            let ms = 5.0 + (i % 7) as f32 * 0.8;
            t += ms as f64;
            w.push(frame(t, ms, 2.0), PresentMode::IndependentFlip);
        }
        assert_eq!(w.stats().unwrap().cap_fps, None);
    }

    #[test]
    fn real_capture_average_matches_a_direct_calculation() {
        let csv = include_str!("../tests/fixtures/presentmon-2.6.0.csv");
        let mut lines = csv.lines();
        let schema = CsvSchema::from_header(lines.next().unwrap()).unwrap();
        let dwm: Vec<FrameRecord> = lines.filter_map(|l| schema.parse(l)).filter(|r| r.pid == 2092).collect();

        let mut w = FrameWindow::default();
        for r in &dwm {
            w.push(Frame::from(r), r.present_mode);
        }
        let s = w.stats().unwrap();

        // DWM only presents when the screen changes, so its rate is irregular; check our math, not a rate.
        let latest = dwm.last().unwrap().time_ms;
        let recent: Vec<f64> = dwm.iter().filter(|r| r.time_ms >= latest - AVG_WINDOW_MS).map(|r| r.frame_ms).collect();
        let expected = recent.len() as f64 * 1000.0 / recent.iter().sum::<f64>();
        assert!((s.avg_fps as f64 - expected).abs() < 0.01, "avg {} expected {}", s.avg_fps, expected);
        assert_eq!(w.present_mode(), Some(PresentMode::ExclusiveFullscreen));
        assert!(s.gpu_busy_pct.unwrap() < 50.0);
    }

    #[test]
    fn view_flags_a_far_lower_point_one_percent_low() {
        use crate::model::CaptureState;
        let stats = FrameStats { avg_fps: 240.0, low01_fps: Some(110.0), ..Default::default() };
        let v = view(CaptureState::Capturing, None, Some(stats), Some(PresentMode::IndependentFlip), vec![]);
        assert!(v.low01_warn);
        let stats = FrameStats { avg_fps: 240.0, low01_fps: Some(150.0), ..Default::default() };
        assert!(!view(CaptureState::Capturing, None, Some(stats), None, vec![]).low01_warn);
    }

    #[test]
    fn view_hides_stale_numbers_when_not_capturing() {
        use crate::model::CaptureState;
        let stats = FrameStats { avg_fps: 240.0, ..Default::default() };
        let v = view(CaptureState::NeedsPermission, Some("x".into()), Some(stats), None, vec![]);
        assert_eq!(v.avg_fps, None);
        assert_eq!(v.state, CaptureState::NeedsPermission);
    }

    #[test]
    fn present_mode_ignores_unknown_rows() {
        let mut w = FrameWindow::default();
        w.push(frame(1.0, 5.0, 1.0), PresentMode::Composed);
        w.push(frame(6.0, 5.0, 1.0), PresentMode::Unknown);
        assert_eq!(w.present_mode(), Some(PresentMode::Composed));
    }
}
