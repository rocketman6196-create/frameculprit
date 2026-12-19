//! FPS without DLSS, with DLSS, and with DLSS + Frame Generation, measured side by side for one game.
//!
//! While upscaling is on, nothing can tell what the frame rate would be without it, so each mode is measured on its
//! own: the player sets it in the game and presses Measure. After a countdown to get back into the game, the frames of
//! the next half minute are counted. FrameCulprit can't see which mode is set; it only notices generated frames, and
//! says so when they don't fit the row. FSR and XeSS work the same way.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::frames::Frame;
use crate::session::FrameHistogram;

/// Time to switch back to the game after pressing Measure.
pub const COUNTDOWN_S: f64 = 5.0;
pub const MEASURE_S: f64 = 30.0;
/// The game has to draw for at least this much of it.
const MIN_DRAWN_MS: f64 = 20_000.0;
const MIN_FRAMES: u64 = 100;
/// Share of frames added by Frame Generation from which a run counts as having it.
const GENERATED_SHARE: f64 = 0.10;

/// What the player set in the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DlssMode {
    /// No upscaling.
    Off,
    /// Upscaling (DLSS, FSR or XeSS), no Frame Generation.
    On,
    /// Upscaling and Frame Generation.
    FrameGen,
}

impl DlssMode {
    pub const ALL: [DlssMode; 3] = [DlssMode::Off, DlssMode::On, DlssMode::FrameGen];

    pub fn as_str(self) -> &'static str {
        match self {
            DlssMode::Off => "off",
            DlssMode::On => "on",
            DlssMode::FrameGen => "frameGen",
        }
    }
}

/// What was measured doesn't fit the mode it was measured for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DlssDoubt {
    /// Generated frames in a mode that shouldn't have any.
    GeneratedFrames,
    /// No generated frames noticed with Frame Generation: it was off, or it spaces them so evenly that they can't be
    /// told from rendered ones.
    NoGeneratedFrames,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DlssResult {
    pub mode: DlssMode,
    /// Unix time in milliseconds when it was measured.
    pub measured_ms: f64,
    /// Seconds of drawn frames it's based on.
    pub seconds: f32,
    /// Frames on the screen a second.
    pub fps: f32,
    /// How many of them the game rendered, when generated ones were noticed.
    pub rendered_fps: Option<f32>,
    /// Of rendered frames.
    pub low1_fps: Option<f32>,
    pub doubt: Option<DlssDoubt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DlssMeasuring {
    pub mode: DlssMode,
    /// Still counting down; frames aren't counted yet.
    pub countdown: bool,
    /// Seconds left of the countdown or the measuring.
    pub left_s: f32,
}

/// The comparison card: results of the running game, or of the last one until another starts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DlssStatus {
    pub game_exe: Option<String>,
    pub game_name: Option<String>,
    pub results: Vec<DlssResult>,
    pub measuring: Option<DlssMeasuring>,
    /// Why the last measurement gave no result.
    pub message: Option<String>,
}

#[derive(Debug)]
struct Run {
    mode: DlssMode,
    /// Unix ms when counting starts.
    from_ms: f64,
    frames: FrameHistogram,
    drawn_ms: f64,
    shown: u64,
    sent: u64,
}

/// One measurement at a time. Fed with every frame by the capture, and asked once a second how far it is.
#[derive(Debug, Default)]
pub struct Measurer {
    run: Option<Run>,
}

impl Measurer {
    /// Starts the countdown, replacing a measurement in progress.
    pub fn start(&mut self, mode: DlssMode, now_ms: f64) {
        self.run = Some(Run {
            mode,
            from_ms: now_ms + COUNTDOWN_S * 1000.0,
            frames: FrameHistogram::default(),
            drawn_ms: 0.0,
            shown: 0,
            sent: 0,
        });
    }

    /// Ends a measurement without a result; `false` when there was none.
    pub fn cancel(&mut self) -> bool {
        self.run.take().is_some()
    }

    pub fn on_frame(&mut self, frame: &Frame, now_ms: f64) {
        let Some(r) = &mut self.run else { return };
        if now_ms < r.from_ms || now_ms > r.from_ms + MEASURE_S * 1000.0 {
            return;
        }
        // The first frame after a pause took as long as the pause; only what was drawn inside the run counts.
        if frame.ms as f64 > now_ms - r.from_ms + 250.0 {
            return;
        }
        r.frames.push(frame.ms);
        r.drawn_ms += frame.ms as f64;
        r.shown += frame.shown.max(1) as u64;
        r.sent += frame.sent as u64;
    }

    pub fn status(&self, now_ms: f64) -> Option<DlssMeasuring> {
        let r = self.run.as_ref()?;
        let countdown = now_ms < r.from_ms;
        let until = if countdown { r.from_ms } else { r.from_ms + MEASURE_S * 1000.0 };
        Some(DlssMeasuring { mode: r.mode, countdown, left_s: ((until - now_ms).max(0.0) / 1000.0) as f32 })
    }

    /// The result once the time is up, or why there is none.
    pub fn finish(&mut self, now_ms: f64) -> Option<Result<DlssResult, String>> {
        if now_ms < self.run.as_ref()?.from_ms + MEASURE_S * 1000.0 {
            return None;
        }
        let r = self.run.take()?;
        let rendered = r.frames.frames();
        if rendered < MIN_FRAMES || r.drawn_ms < MIN_DRAWN_MS {
            return Some(Err(format!(
                "Nothing saved: the game drew frames for only {:.0} of {MEASURE_S:.0} seconds. Switch back to it during \
                 the countdown and keep playing.",
                (r.drawn_ms / 1000.0).min(MEASURE_S)
            )));
        }
        let generated = r.sent > rendered && (r.sent - rendered) as f64 >= r.sent as f64 * GENERATED_SHARE;
        let per_second = |n: u64| (n as f64 * 1000.0 / r.drawn_ms) as f32;
        Some(Ok(DlssResult {
            mode: r.mode,
            measured_ms: now_ms,
            seconds: (r.drawn_ms / 1000.0) as f32,
            fps: per_second(r.shown),
            rendered_fps: generated.then(|| per_second(rendered)),
            low1_fps: r.frames.lows().0,
            doubt: match (r.mode, generated) {
                (DlssMode::FrameGen, false) => Some(DlssDoubt::NoGeneratedFrames),
                (DlssMode::Off | DlssMode::On, true) => Some(DlssDoubt::GeneratedFrames),
                _ => None,
            },
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays frames of `ms` (each standing for `sent` frames, all shown) for `seconds`, then asks for the result.
    fn measure(mode: DlssMode, ms: f32, sent: u32, seconds: f64) -> Result<DlssResult, String> {
        let mut m = Measurer::default();
        m.start(mode, 1000.0);
        let mut t = 1000.0;
        while t < 1000.0 + seconds * 1000.0 {
            t += ms as f64;
            m.on_frame(&Frame { shown: sent, sent, ..Frame::new(t, ms) }, t);
        }
        m.finish(36_000.0).expect("time is up")
    }

    #[test]
    fn counts_down_then_measures_then_gives_the_result() {
        let mut m = Measurer::default();
        assert_eq!(m.status(0.0), None);
        m.start(DlssMode::On, 0.0);
        assert_eq!(m.status(2000.0), Some(DlssMeasuring { mode: DlssMode::On, countdown: true, left_s: 3.0 }));
        assert_eq!(m.status(10_000.0), Some(DlssMeasuring { mode: DlssMode::On, countdown: false, left_s: 25.0 }));
        assert!(m.finish(34_000.0).is_none(), "not yet");
        assert!(m.finish(35_000.0).is_some());
        assert_eq!(m.status(35_000.0), None);
    }

    #[test]
    fn without_generated_frames() {
        let r = measure(DlssMode::Off, 10.0, 1, 40.0).unwrap();
        assert!((r.fps - 100.0).abs() < 0.5);
        assert!((r.low1_fps.unwrap() - 100.0).abs() < 1.5);
        assert_eq!((r.rendered_fps, r.doubt), (None, None));
        assert!((r.seconds - 30.0).abs() < 0.2, "the countdown isn't measured: {}", r.seconds);
    }

    #[test]
    fn with_generated_frames() {
        let r = measure(DlssMode::FrameGen, 20.0, 2, 40.0).unwrap();
        assert!((r.fps - 100.0).abs() < 0.5);
        assert!((r.rendered_fps.unwrap() - 50.0).abs() < 0.5);
        assert!((r.low1_fps.unwrap() - 50.0).abs() < 1.0, "lows are of rendered frames");
        assert_eq!(r.doubt, None);
    }

    #[test]
    fn a_result_that_does_not_fit_its_row_says_so() {
        assert_eq!(measure(DlssMode::On, 20.0, 2, 40.0).unwrap().doubt, Some(DlssDoubt::GeneratedFrames));
        assert_eq!(measure(DlssMode::Off, 20.0, 3, 40.0).unwrap().doubt, Some(DlssDoubt::GeneratedFrames));
        assert_eq!(measure(DlssMode::FrameGen, 20.0, 1, 40.0).unwrap().doubt, Some(DlssDoubt::NoGeneratedFrames));
    }

    #[test]
    fn too_little_play_gives_no_result() {
        let e = measure(DlssMode::On, 10.0, 1, 15.0).unwrap_err();
        assert!(e.contains("only 10 of 30 seconds"), "{e}");
    }

    #[test]
    fn a_pause_before_the_run_is_not_part_of_it() {
        let mut m = Measurer::default();
        m.start(DlssMode::On, 0.0);
        // Minimised for a minute; the first frame back carries all of it.
        m.on_frame(&Frame::new(6000.0, 60_000.0), 6000.0);
        for i in 0..2400 {
            let t = 6010.0 + i as f64 * 10.0;
            m.on_frame(&Frame::new(t, 10.0), t);
        }
        let r = m.finish(35_000.0).unwrap().unwrap();
        assert!((r.fps - 100.0).abs() < 0.5, "{}", r.fps);
    }

    #[test]
    fn cancelling_leaves_nothing() {
        let mut m = Measurer::default();
        assert!(!m.cancel());
        m.start(DlssMode::Off, 0.0);
        assert!(m.cancel());
        assert!(m.finish(1e9).is_none());
    }
}
