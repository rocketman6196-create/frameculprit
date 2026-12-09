//! Clips: instant replay ("save the last 30 seconds") and manual recording of the game window, encoded by the GPU
//! through Windows' own media stack. Replay keeps a rolling set of short segment files; saving joins the newest
//! ones into one MP4 without re-encoding.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const SEGMENT_S: f64 = 4.0;
pub const REPLAY_CHOICES_S: [u32; 4] = [15, 30, 60, 120];
pub const DEFAULT_SAVE_HOTKEY: &str = "Alt+Shift+S";
pub const DEFAULT_RECORD_HOTKEY: &str = "Alt+Shift+R";
/// Recording stops (and replay pauses) below this much free space.
pub const MIN_FREE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// The frame rate of clips and recordings is the user's choice, and files play at it. Frames that arrive faster
/// are dropped before encoding. When fewer arrive (Windows hands over a window's picture no more often than the
/// screen shows it, and a game may be slower still) the encoder repeats frames to fill the rate.
pub const MIN_FPS: u32 = 15;
pub const MAX_FPS: u32 = 240;
pub const DEFAULT_FPS: u32 = 60;
/// The rates offered as buttons; any whole number from `MIN_FPS` to `MAX_FPS` can be typed.
pub const FPS_PRESETS: [u32; 5] = [30, 60, 120, 144, 240];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ClipQuality {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ClipSettings {
    /// Keep the last `replay_s` seconds of the game ready to save. Off by default: it keeps the GPU encoder busy.
    pub replay: bool,
    pub replay_s: u32,
    pub save_hotkey: String,
    pub record_hotkey: String,
    pub quality: ClipQuality,
    /// Frames per second to record at most, `MIN_FPS` to `MAX_FPS`.
    pub fps: u32,
    /// Include what you hear (system audio).
    pub audio: bool,
    /// Where clips go; `None` is `Videos\FrameCulprit`.
    pub folder: Option<String>,
}

impl Default for ClipSettings {
    fn default() -> Self {
        Self {
            replay: false,
            replay_s: 30,
            save_hotkey: DEFAULT_SAVE_HOTKEY.into(),
            record_hotkey: DEFAULT_RECORD_HOTKEY.into(),
            quality: ClipQuality::Medium,
            fps: DEFAULT_FPS,
            audio: true,
            folder: None,
        }
    }
}

impl ClipSettings {
    pub fn sanitized(mut self) -> Self {
        if !REPLAY_CHOICES_S.contains(&self.replay_s) {
            self.replay_s = 30;
        }
        self.save_hotkey = crate::hotkey::parse(&self.save_hotkey).map_or(DEFAULT_SAVE_HOTKEY.into(), crate::hotkey::format);
        self.record_hotkey =
            crate::hotkey::parse(&self.record_hotkey).map_or(DEFAULT_RECORD_HOTKEY.into(), crate::hotkey::format);
        if self.record_hotkey == self.save_hotkey {
            self.record_hotkey = if self.save_hotkey == DEFAULT_RECORD_HOTKEY { DEFAULT_SAVE_HOTKEY } else { DEFAULT_RECORD_HOTKEY }.into();
        }
        self.fps = if self.fps == 0 { DEFAULT_FPS } else { self.fps.clamp(MIN_FPS, MAX_FPS) };
        self.folder = self.folder.map(|f| f.trim().to_owned()).filter(|f| !f.is_empty());
        self
    }
}

/// Bits per second for H.264: about 0.1 / 0.17 / 0.28 bits per pixel per frame at 60 FPS. Other rates scale by
/// `(fps / 60)^0.75`, not in proportion: more frames a second need more bits, but each differs less from the one
/// before, so a 120 FPS file is about 1.7 times a 60 FPS one, not twice.
pub fn bitrate(width: u32, height: u32, fps: u32, q: ClipQuality) -> u32 {
    let bpp = match q {
        ClipQuality::Low => 0.10,
        ClipQuality::Medium => 0.17,
        ClipQuality::High => 0.28,
    };
    let rate = (fps.clamp(MIN_FPS, MAX_FPS) as f64 / 60.0).powf(0.75);
    ((width as f64 * height as f64 * 60.0 * bpp * rate) as u32).clamp(4_000_000, 160_000_000)
}

/// Chooses which of the frames Windows delivers go to the encoder, so a file averages the chosen rate.
///
/// It keeps a schedule (one frame due every `1 / fps`) instead of asking for a minimum gap since the last frame.
/// With a gap, 50 FPS on a 60 Hz screen would drop every other frame (16.7 ms is under 20) and give 30; with a
/// schedule, five frames in six are kept. Times are capture timestamps in 100-ns ticks.
#[derive(Debug, Clone)]
pub struct FramePacer {
    interval: i64,
    /// A frame this much early still counts as on time: a tenth of the interval, 1 ms at most.
    tolerance: i64,
    due: Option<i64>,
}

impl FramePacer {
    pub fn new(fps: u32) -> Self {
        let interval = 10_000_000 / fps.clamp(MIN_FPS, MAX_FPS) as i64;
        Self { interval, tolerance: (interval / 10).min(10_000), due: None }
    }

    /// Ticks between two frames at the chosen rate.
    pub fn interval_ticks(&self) -> i64 {
        self.interval
    }

    /// Whether the frame captured at `ts` is encoded.
    pub fn take(&mut self, ts: i64) -> bool {
        match self.due {
            Some(due) if ts < due - self.tolerance => false,
            Some(due) => {
                let next = due + self.interval;
                // More than a frame late (the game is slower than the rate, or the picture stood still): start
                // the schedule again from here instead of letting a burst catch up.
                self.due = Some(if ts > next { ts + self.interval } else { next });
                true
            }
            None => {
                self.due = Some(ts + self.interval);
                true
            }
        }
    }
}

/// H.264 encoders want even sizes; capture sizes aren't always.
pub fn even(n: u32) -> u32 {
    n.max(2) & !1
}

/// One finished replay segment.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub path: String,
    /// Seconds of video in it.
    pub duration_s: f64,
}

/// The finished replay segments, oldest first, trimmed to what a save could need.
#[derive(Debug, Default)]
pub struct ReplayRing {
    segments: Vec<Segment>,
}

impl ReplayRing {
    /// Adds a finished segment; returns the files no longer needed for `keep_s` seconds, for deletion.
    pub fn push(&mut self, seg: Segment, keep_s: f64) -> Vec<String> {
        self.segments.push(seg);
        let mut total: f64 = self.segments.iter().map(|s| s.duration_s).sum();
        let mut dropped = Vec::new();
        // Keep one segment beyond the window, so a save right after a rotation still reaches back far enough.
        while self.segments.len() > 1 && total - self.segments[0].duration_s >= keep_s + SEGMENT_S {
            total -= self.segments[0].duration_s;
            dropped.push(self.segments.remove(0).path);
        }
        dropped
    }

    /// The newest segments that together cover at least `want_s` seconds (all of them if there's less), oldest
    /// first.
    pub fn last(&self, want_s: f64) -> Vec<Segment> {
        let mut total = 0.0;
        let mut out = Vec::new();
        for s in self.segments.iter().rev() {
            if total >= want_s {
                break;
            }
            total += s.duration_s;
            out.push(s.clone());
        }
        out.reverse();
        out
    }

    pub fn total_s(&self) -> f64 {
        self.segments.iter().map(|s| s.duration_s).sum()
    }

    /// Removes everything; returns the files to delete.
    pub fn clear(&mut self) -> Vec<String> {
        self.segments.drain(..).map(|s| s.path).collect()
    }
}

/// For the dashboard and overlay.
#[derive(Debug, Clone, PartialEq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClipStatus {
    /// Replay is capturing the game now.
    pub replay_active: bool,
    /// Seconds a save would contain right now.
    pub replay_ready_s: f32,
    pub recording: bool,
    pub recording_s: f32,
    /// The frame rate clips and recordings are made at: files play at this rate.
    pub fps: u32,
    /// New frames that went to the encoder in the last second, while capturing. Below `fps` when the game or the
    /// monitor is slower, or when the picture didn't change; the encoder then repeats frames to fill the file's
    /// rate (measured: 144 asked on a 60 Hz screen gave a 144 FPS file with 60 new frames a second).
    pub capture_fps: Option<f32>,
    /// The clip or recording saved most recently (full path).
    pub last_saved: Option<String>,
    /// Unix ms of `last_saved`.
    pub last_saved_ms: Option<f64>,
    /// Why replay or recording can't run, or what went wrong.
    pub message: Option<String>,
    pub save_hotkey: String,
    pub record_hotkey: String,
    pub hotkey_message: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(n: u32) -> Segment {
        Segment { path: format!("s{n}.mp4"), duration_s: SEGMENT_S }
    }

    #[test]
    fn ring_keeps_just_enough() {
        let mut r = ReplayRing::default();
        let mut dropped = Vec::new();
        for n in 0..20 {
            dropped.extend(r.push(seg(n), 30.0));
        }
        // 30 s window + one segment of slack = 9 segments of 4 s.
        assert!(r.total_s() >= 30.0 + SEGMENT_S && r.total_s() < 30.0 + 2.0 * SEGMENT_S, "{}", r.total_s());
        assert_eq!(dropped.first().map(String::as_str), Some("s0.mp4"));
        let last = r.last(30.0);
        assert_eq!(last.len(), 8);
        assert_eq!(last.last().unwrap().path, "s19.mp4");
        assert_eq!(last.first().unwrap().path, "s12.mp4");
        assert_eq!(r.last(500.0).len(), r.clear().len());
    }

    #[test]
    fn settings_and_numbers_stay_sane() {
        let s = ClipSettings { replay_s: 45, save_hotkey: "alt+shift+r".into(), record_hotkey: "Alt+Shift+R".into(), ..Default::default() }
            .sanitized();
        assert_eq!(s.replay_s, 30);
        assert_eq!((s.save_hotkey.as_str(), s.record_hotkey.as_str()), ("Alt+Shift+R", "Alt+Shift+S"), "never the same hotkey");
        assert!(!ClipSettings::default().replay, "replay is opt-in");
        assert_eq!(bitrate(1920, 1080, 60, ClipQuality::Medium), 21_150_720);
        assert_eq!(bitrate(640, 360, 60, ClipQuality::Low), 4_000_000, "floor");
        assert_eq!((even(1919), even(1)), (1918, 2));
    }

    #[test]
    fn the_frame_rate_is_the_users_within_limits() {
        assert_eq!(ClipSettings::default().fps, 60);
        let fps = |fps: u32| ClipSettings { fps, ..Default::default() }.sanitized().fps;
        assert_eq!((fps(30), fps(90), fps(165), fps(240)), (30, 90, 165, 240), "any whole number in range");
        assert_eq!((fps(0), fps(5), fps(1000)), (60, 15, 240), "out of range is pulled in; nothing is the default");
        let old: ClipSettings = serde_json::from_str(r#"{"replay":true,"quality":"high"}"#).unwrap();
        assert_eq!((old.fps, old.replay), (60, true), "a settings file from before the choice records at 60");
        assert!(FPS_PRESETS.iter().all(|f| (MIN_FPS..=MAX_FPS).contains(f)));
    }

    #[test]
    fn more_frames_cost_more_bits_but_not_in_proportion() {
        let at = |fps| bitrate(1920, 1080, fps, ClipQuality::Medium) as f64;
        assert!(at(30) < at(60) && at(60) < at(120) && at(120) < at(240));
        let double = at(120) / at(60);
        assert!((1.6..1.8).contains(&double), "{double}");
        assert_eq!(bitrate(3840, 2160, 240, ClipQuality::High), 160_000_000, "ceiling");
    }

    /// Frames kept per second when `screen_hz` frames a second arrive for ten seconds.
    fn kept_per_second(fps: u32, screen_hz: f64) -> f64 {
        let mut pacer = FramePacer::new(fps);
        let frames = (screen_hz * 10.0) as i64;
        let kept = (0..frames).filter(|n| pacer.take((*n as f64 * 10_000_000.0 / screen_hz) as i64)).count();
        kept as f64 / 10.0
    }

    #[test]
    fn the_file_averages_the_chosen_rate_whatever_the_screen_does() {
        for (fps, hz) in [(60, 60.0), (30, 60.0), (60, 144.0), (120, 144.0), (60, 240.0), (144, 144.0), (240, 240.0)] {
            let got = kept_per_second(fps, hz);
            assert!((got - fps as f64).abs() <= 1.0, "{fps} FPS on a {hz} Hz screen kept {got}");
        }
        // A rate that doesn't divide the refresh rate: a minimum gap would give 30 here.
        let got = kept_per_second(50, 60.0);
        assert!((got - 50.0).abs() <= 1.0, "50 FPS on a 60 Hz screen kept {got}");
        let got = kept_per_second(100, 144.0);
        assert!((got - 100.0).abs() <= 1.5, "100 FPS on a 144 Hz screen kept {got}");
    }

    #[test]
    fn a_slower_game_keeps_every_frame() {
        // The screen (or the game) is slower than the chosen rate: nothing is dropped, nothing invented.
        assert_eq!(kept_per_second(240, 60.0), 60.0);
        assert_eq!(kept_per_second(60, 40.0), 40.0);
        // After the picture stood still for two seconds, frames don't burst through to catch up.
        let mut pacer = FramePacer::new(60);
        assert!(pacer.take(0));
        assert!(pacer.take(20_000_000));
        assert!(!pacer.take(20_040_000), "4 ms after the last one is too soon at 60 FPS");
        assert!(pacer.take(20_166_667));
        assert_eq!(FramePacer::new(60).interval_ticks(), 166_666);
    }
}
