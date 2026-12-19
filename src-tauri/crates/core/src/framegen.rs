//! Tells the frames a game rendered from the ones Frame Generation added (DLSS, FSR or XeSS), by their timing.
//!
//! Frame Generation that doesn't space its frames evenly shows a clear pattern: each frame the game rendered takes
//! its usual time (17 to 70 ms, say) and the generated one follows a fraction of a millisecond later. This looks for
//! that pattern over the last few seconds. While it is there, a generated frame's time is added to the rendered frame
//! next to it, so frame time, the lows and stutters describe what the game really rendered.
//!
//! Evenly spaced generated frames look exactly like rendered ones from outside the game, so they aren't split: the
//! app then shows one FPS number and claims nothing.

use std::collections::VecDeque;

use crate::frames::Frame;

/// How far back the pattern is looked for.
const WINDOW_MS: f64 = 3_000.0;
/// The pattern is checked this often, in capture time.
const CHECK_MS: f64 = 250.0;
/// Frames needed before anything is claimed.
const MIN_FRAMES: usize = 30;
/// A generated frame follows its neighbour within this long...
const SHORT_MAX_MS: f32 = 1.5;
/// ...and within this share of a slow frame's time, so a game that really draws 1000 frames a second doesn't match.
const SHORT_RATIO: f32 = 0.15;
/// Most frames generated for one rendered frame (DLSS 4 makes up to three).
const MAX_RUN: u32 = 3;
/// Share of frames that must be generated to say so. One for each rendered frame is 50 %, three are 75 %.
const ON_SHARE: f32 = 0.28;
/// Below this share it's over. Lower than [`ON_SHARE`], so the numbers don't jump back and forth.
const OFF_SHARE: f32 = 0.10;
/// Very short frames in longer runs than [`MAX_RUN`] aren't Frame Generation (a menu at 2000 FPS, for example).
const MAX_STRAY_SHARE: f32 = 0.10;

/// What pushing a frame led to.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Split {
    /// The frame to count, if it's complete: a generated frame waits for the rendered one it belongs to.
    pub frame: Option<Frame>,
    /// Frame Generation was just noticed or is just over: numbers from before don't compare with those after.
    pub switched: bool,
}

#[derive(Debug, Default)]
pub struct FrameSplitter {
    recent: VecDeque<(f64, f32)>,
    active: bool,
    short_ms: f32,
    next_check: f64,
    /// Generated frames waiting for their rendered one.
    held: Option<Frame>,
    held_count: u32,
    scratch: Vec<f32>,
}

impl FrameSplitter {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Generated frames are being told apart right now.
    pub fn active(&self) -> bool {
        self.active
    }

    pub fn push(&mut self, frame: Frame) -> Split {
        self.recent.push_back((frame.t_ms, frame.ms));
        while self.recent.front().is_some_and(|f| f.0 < frame.t_ms - WINDOW_MS) {
            self.recent.pop_front();
        }
        let was = self.active;
        if frame.t_ms >= self.next_check {
            self.next_check = frame.t_ms + CHECK_MS;
            self.check();
        }

        let generated = self.active && frame.ms <= self.short_ms && self.held_count < MAX_RUN;
        let whole = match self.held.take() {
            Some(held) => join(held, frame),
            None => frame,
        };
        let frame = if generated {
            self.held = Some(whole);
            self.held_count += 1;
            None
        } else {
            self.held_count = 0;
            Some(whole)
        };
        Split { frame, switched: was != self.active }
    }

    /// Looks for the pattern in the last few seconds.
    fn check(&mut self) {
        let n = self.recent.len();
        if n < MIN_FRAMES {
            return;
        }
        self.scratch.clear();
        self.scratch.extend(self.recent.iter().map(|f| f.1));
        let rank = n * 9 / 10;
        let (_, slow, _) = self.scratch.select_nth_unstable_by(rank, f32::total_cmp);
        let short_ms = (*slow * SHORT_RATIO).min(SHORT_MAX_MS);

        let (mut paired, mut stray, mut run) = (0u32, 0u32, 0u32);
        for (_, ms) in &self.recent {
            if *ms <= short_ms {
                run += 1;
                if run <= MAX_RUN { paired += 1 } else { stray += 1 }
            } else {
                run = 0;
            }
        }
        let (paired, stray) = (paired as f32 / n as f32, stray as f32 / n as f32);
        self.active = stray < MAX_STRAY_SHARE && paired >= if self.active { OFF_SHARE } else { ON_SHARE };
        self.short_ms = short_ms;
    }
}

/// Two frames as one rendered frame: their times add up.
fn join(a: Frame, b: Frame) -> Frame {
    let sum = |a: Option<f32>, b: Option<f32>| match (a, b) {
        (Some(a), Some(b)) => Some(a + b),
        (a, b) => a.or(b),
    };
    Frame {
        t_ms: b.t_ms,
        ms: a.ms + b.ms,
        cpu_busy_ms: sum(a.cpu_busy_ms, b.cpu_busy_ms),
        gpu_busy_ms: sum(a.gpu_busy_ms, b.gpu_busy_ms),
        displayed: a.displayed || b.displayed,
        shown: a.shown_or_zero() + b.shown_or_zero(),
        sent: a.sent + b.sent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::FrameWindow;
    use crate::presentmon::PresentMode;

    struct Game {
        t: f64,
        split: FrameSplitter,
        window: FrameWindow,
        switches: u32,
    }

    impl Game {
        fn new() -> Self {
            Self { t: 0.0, split: FrameSplitter::default(), window: FrameWindow::default(), switches: 0 }
        }

        fn frame(&mut self, ms: f32, displayed: bool) {
            self.t += ms as f64;
            let frame = Frame { displayed, gpu_busy_ms: Some(ms * 0.5), ..Frame::new(self.t, ms) };
            let s = self.split.push(frame);
            if s.switched {
                self.switches += 1;
                self.window.clear();
            }
            if let Some(f) = s.frame {
                self.window.push(f, PresentMode::IndependentFlip);
            }
        }

        fn play(&mut self, seconds: f64, pattern: impl Fn(usize) -> f32) {
            let end = self.t + seconds * 1000.0;
            let mut i = 0;
            while self.t < end {
                self.frame(pattern(i), true);
                i += 1;
            }
        }
    }

    #[test]
    fn one_generated_frame_for_each_rendered_one() {
        let mut g = Game::new();
        g.play(20.0, |i| if i % 2 == 0 { 45.0 } else { 0.3 });
        assert!(g.split.active());
        let s = g.window.stats().unwrap();
        assert!((s.avg_fps - 2000.0 / 45.3).abs() < 0.2, "on screen: {}", s.avg_fps);
        assert!((s.rendered_fps.unwrap() - 1000.0 / 45.3).abs() < 0.2);
        assert!((s.frame_time_ms - 45.3).abs() < 0.1, "frame time is the rendered frame's");
        assert_eq!(s.stutters, 0, "the pattern itself is no stutter");
        assert!((s.low1_fps.unwrap() - 1000.0 / 45.3).abs() < 0.2);
        assert!((s.gpu_busy_pct.unwrap() - 50.0).abs() < 1.0);
        assert_eq!(s.hidden_fps, Some(0.0));
        assert_eq!(g.switches, 1);
    }

    #[test]
    fn two_and_three_generated_frames() {
        for extra in [2, 3] {
            let mut g = Game::new();
            g.play(10.0, |i| if i % (extra + 1) == 0 { 24.0 } else { 0.4 });
            let s = g.window.stats().unwrap();
            let ratio = s.avg_fps / s.rendered_fps.expect("split");
            assert!((ratio - (extra + 1) as f32).abs() < 0.1, "{extra}: {ratio}");
        }
    }

    /// The shares and times of the game this was written for: 40 % rendered at 17 to 73 ms, the rest within 0.65 ms.
    #[test]
    fn an_uneven_mix_like_the_one_in_the_history() {
        let mut g = Game::new();
        g.play(60.0, |i| match i % 5 {
            0 => 17.0 + (i * 7 % 56) as f32,
            3 => 30.0 + (i * 11 % 43) as f32,
            _ => 0.25 + (i % 4) as f32 * 0.1,
        });
        let s = g.window.stats().unwrap();
        let rendered = s.rendered_fps.expect("split");
        assert!((s.avg_fps / rendered - 2.5).abs() < 0.2, "{} of {}", rendered, s.avg_fps);
        assert_eq!(g.switches, 1, "stays on");
    }

    #[test]
    fn frames_that_never_reach_the_screen_are_not_counted_as_on_screen() {
        let mut g = Game::new();
        for _ in 0..300 {
            g.frame(40.0, true);
            g.frame(0.3, false);
        }
        let s = g.window.stats().unwrap();
        let rendered = s.rendered_fps.unwrap();
        assert!((s.avg_fps - rendered).abs() < 0.01, "nothing extra was shown");
        assert!((s.hidden_fps.unwrap() - rendered).abs() < 0.5);
    }

    #[test]
    fn games_without_frame_generation_are_left_alone() {
        let patterns: [fn(usize) -> f32; 6] = [
            |_| 1.0,                                  // 1000 FPS
            |_| 0.4,                                  // a menu at 2500 FPS
            |i| 16.0 + (i % 5) as f32,                // ordinary
            |i| if i % 20 == 0 { 60.0 } else { 4.0 }, // stutters
            |i| if i % 2 == 0 { 12.0 } else { 5.0 },  // uneven but both rendered
            |i| if i % 30 == 0 { 25.0 } else { 0.8 }, // very fast with regular hitches
        ];
        for (n, p) in patterns.iter().enumerate() {
            let mut g = Game::new();
            g.play(12.0, p);
            assert_eq!(g.switches, 0, "pattern {n}");
            assert_eq!(g.window.stats().unwrap().rendered_fps, None, "pattern {n}");
        }
    }

    #[test]
    fn a_fast_menu_before_the_game_is_not_frame_generation() {
        let mut g = Game::new();
        g.play(5.0, |_| 0.5);
        g.play(20.0, |_| 20.0);
        g.play(5.0, |_| 0.5);
        assert_eq!(g.switches, 0);
    }

    #[test]
    fn switching_it_on_and_off_is_noticed_within_seconds() {
        let mut g = Game::new();
        g.play(10.0, |_| 20.0);
        assert!(!g.split.active());
        g.play(3.5, |i| if i % 2 == 0 { 25.0 } else { 0.3 });
        assert!(g.split.active());
        g.play(3.5, |_| 20.0);
        assert!(!g.split.active());
        assert_eq!(g.switches, 2);
        let s = g.window.stats().unwrap();
        assert_eq!(s.rendered_fps, None);
        assert!((s.avg_fps - 50.0).abs() < 0.5);
    }

    #[test]
    fn real_stutters_still_count_while_it_is_on() {
        let mut g = Game::new();
        g.play(10.0, |i| if i % 2 == 0 { 20.0 } else { 0.3 });
        g.frame(140.0, true);
        g.play(5.0, |i| if i % 2 == 0 { 20.0 } else { 0.3 });
        assert_eq!(g.window.stats().unwrap().stutters, 1);
    }

    #[test]
    fn no_time_is_lost_or_added() {
        let mut s = FrameSplitter::default();
        let (mut t, mut total, mut out) = (0.0f64, 0.0f64, 0.0f64);
        for i in 0..4000 {
            let ms = if i % 3 == 0 { 30.0 } else { 0.4 };
            t += ms as f64;
            total += ms as f64;
            out += s.push(Frame::new(t, ms)).frame.map_or(0.0, |f| f.ms as f64);
        }
        assert!((total - out).abs() < 1.5, "{total} in, {out} out");
    }
}
