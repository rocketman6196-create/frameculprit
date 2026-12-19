//! Clips: instant replay ("save the last 30 seconds") and manual recording of the game window, encoded by the GPU
//! through Windows' own media stack. Replay keeps a rolling set of short segment files; saving joins the newest
//! ones into one MP4 without re-encoding.

use std::collections::VecDeque;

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
/// screen shows it, and a game may be slower still) pictures are repeated to fill the rate ([`SlotClock`]).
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
        self.save_hotkey =
            crate::hotkey::parse(&self.save_hotkey).map_or(DEFAULT_SAVE_HOTKEY.into(), crate::hotkey::format);
        self.record_hotkey =
            crate::hotkey::parse(&self.record_hotkey).map_or(DEFAULT_RECORD_HOTKEY.into(), crate::hotkey::format);
        if self.record_hotkey == self.save_hotkey {
            self.record_hotkey =
                if self.save_hotkey == DEFAULT_RECORD_HOTKEY { DEFAULT_SAVE_HOTKEY } else { DEFAULT_RECORD_HOTKEY }
                    .into();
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

/// Lays the pictures Windows delivers on an even timeline: one slot every `1 / fps`, each holding one picture.
///
/// Pictures arrive unevenly (the game's frame times vary, the screen's refresh isn't the file's rate), but a file
/// plays evenly. Each picture goes into the slot nearest to when it was on screen; pictures too many for the rate
/// are left out; a slot nothing arrived for repeats the picture before it. Times are capture timestamps in 100-ns
/// ticks.
///
/// "Nearest" has some slack ([`EARLY`], [`LATE`]): with a screen at the file's own rate, pictures drift slowly against the
/// slots, and a hard boundary would drop and repeat pictures in turn for as long as they arrive close to it.
#[derive(Debug, Clone)]
pub struct SlotClock {
    fps: i64,
    /// When slot 0 is; set by the first picture.
    start: Option<i64>,
    /// The next slot to fill.
    next: i64,
}

/// How far before its slot a picture may be, in slots; an earlier one is left out. Under half a slot, so that of a
/// 60 Hz screen's pictures a 30 FPS file takes those at its slots, not those halfway: they would all show late, and
/// sound would be ahead.
const EARLY: f64 = 0.4;
/// How far after its slot a picture may be before the one before it is repeated to catch up. Well over a slot from
/// [`EARLY`], so that catching up never lands a wobbling picture at the other end, where it would be left out.
const LATE: f64 = 1.0;

/// A still picture's slots are filled as time passes, so more than this many seconds missing at once means the PC
/// slept or hung. That time is cut out: hours of one picture would be encoded otherwise.
const LONGEST_GAP_S: i64 = 10;

/// Where a picture goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    pub slot: i64,
    /// Empty slots right before it, to fill with the previous picture.
    pub repeats: i64,
}

/// Start of slot `n` in a file at `fps`, in ticks. Computed from the slot number, so rounding never adds up.
pub fn slot_ticks(n: i64, fps: u32) -> i64 {
    n * TICKS_PER_S / fps.max(1) as i64
}

impl SlotClock {
    pub fn new(fps: u32) -> Self {
        Self { fps: fps.clamp(MIN_FPS, MAX_FPS) as i64, start: None, next: 0 }
    }

    /// The slot for the picture captured at `ts`, or `None` to leave it out.
    pub fn place(&mut self, ts: i64) -> Option<Placed> {
        self.start.get_or_insert(ts);
        self.cut_long_gap(ts);
        let start = self.start.unwrap_or(ts);
        // How far past the next slot's time the picture is, in slots.
        let late = (ts - start) as f64 * self.fps as f64 / TICKS_PER_S as f64 - self.next as f64;
        if late < -EARLY {
            return None;
        }
        // No more than it takes to be in time again: one picture held for two slots is seen less than for three.
        let repeats = (late - LATE).ceil().max(0.0) as i64;
        let slot = self.next + repeats;
        self.next = slot + 1;
        Some(Placed { slot, repeats })
    }

    /// The picture stands still (a menu, a pause): the slots up to time `ts` that no picture came for, as the first
    /// one and how many.
    pub fn fill_until(&mut self, ts: i64) -> (i64, i64) {
        self.cut_long_gap(ts);
        let first = self.next;
        let Some(start) = self.start else { return (first, 0) };
        let count = ((ts - start) * self.fps / TICKS_PER_S + 1 - first).max(0);
        self.next += count;
        (first, count)
    }

    /// When slot 0 is, in capture time; 0 before the first picture.
    pub fn origin(&self) -> i64 {
        self.start.unwrap_or(0)
    }

    fn cut_long_gap(&mut self, ts: i64) {
        if let Some(start) = self.start.as_mut() {
            let gap = ts - *start - slot_ticks(self.next, self.fps as u32);
            if gap > LONGEST_GAP_S * TICKS_PER_S {
                *start += gap;
            }
        }
    }
}

/// H.264 encoders want even sizes; capture sizes aren't always.
pub fn even(n: u32) -> u32 {
    n.max(2) & !1
}

/// Where a picture of size `src` goes in a file of size `dst`, as (left, top, right, bottom): as large as fits, in
/// its own shape, centred. A window can change size while it's recorded; a video can't.
pub fn fit(src: (u32, u32), dst: (u32, u32)) -> (i32, i32, i32, i32) {
    let scale = (dst.0 as f64 / src.0.max(1) as f64).min(dst.1 as f64 / src.1.max(1) as f64);
    let side = |s: u32, d: u32| (((s as f64 * scale).round() as u32).clamp(2, d.max(2))) as i32 & !1;
    let (w, h) = (side(src.0, dst.0), side(src.1, dst.1));
    let (x, y) = (((dst.0 as i32 - w) / 2) & !1, ((dst.1 as i32 - h) / 2) & !1);
    (x, y, x + w, y + h)
}

/// How many pictures may wait for the encoder: a fifth of a second, within 256 MB of video memory (a picture takes
/// 1.5 bytes a pixel), and at least a few. When all are waiting, new pictures are left out until one is free.
pub fn pool_size(width: u32, height: u32, fps: u32) -> u32 {
    let fits = 256 * 1024 * 1024 / (width as u64 * height as u64 * 3 / 2).max(1);
    (fps / 5).clamp(8, 48).min(fits as u32).max(6)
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
    /// monitor is slower, or when the picture didn't change; pictures are then repeated to fill the file's rate.
    pub capture_fps: Option<f32>,
    /// How often the screen the game is on shows a new picture, per second. With no game, the main screen.
    pub screen_hz: Option<u32>,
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

/// Capture timestamps are in 100-ns ticks.
pub const TICKS_PER_S: i64 = 10_000_000;

/// The capture as the once-a-second update finds it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaptureNow {
    pub running: bool,
    /// The capture thread stopped by itself (the window closed, an error).
    pub ended: bool,
    /// The game it captures, and the frame rate it was started at.
    pub pid: Option<u32>,
    pub fps: u32,
}

/// Why a running capture stops.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StopReason {
    Ended,
    OtherGame,
    /// Every part of a replay must come from one encoder setting, so a new frame rate needs a new capture.
    FpsChanged {
        from: u32,
    },
    /// Neither replay nor a recording wants it any more.
    NotWanted,
}

/// What the update does: stop the capture (and why), then start one. Both together restart it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CapturePlan {
    pub stop: Option<StopReason>,
    pub start: bool,
}

/// Decides, once a second, whether game capture runs. It runs while a game does and replay is on or a recording
/// is running or asked for. A recording keeps the frame rate it started with: a new rate waits until it ends.
pub fn plan_capture(now: CaptureNow, game_pid: Option<u32>, fps: u32, replay: bool, recording: bool) -> CapturePlan {
    let wanted = game_pid.is_some() && (replay || recording);
    let stop = if !now.running {
        None
    } else if now.ended {
        Some(StopReason::Ended)
    } else if now.pid != game_pid {
        Some(StopReason::OtherGame)
    } else if now.fps != fps && !recording {
        Some(StopReason::FpsChanged { from: now.fps })
    } else if !wanted {
        Some(StopReason::NotWanted)
    } else {
        None
    };
    // A capture stopped for any other reason starts again at once if it's still wanted.
    let running = now.running && stop.is_none();
    CapturePlan { stop, start: wanted && !running }
}

/// Whether the replay segment being written closes before the frame at `ts`: there is none, a save asked for it
/// (`rotate`), the picture changed size, or it is [`SEGMENT_S`] long.
pub fn segment_due(open: Option<((u32, u32), i64)>, size: (u32, u32), ts: i64, rotate: bool) -> bool {
    open.is_none_or(|(seg_size, first_ts)| {
        rotate || seg_size != size || (ts - first_ts) as f64 / TICKS_PER_S as f64 >= SEGMENT_S
    })
}

/// Counts the frames that go to the encoder and gives their rate once a second of capture time has passed.
#[derive(Debug, Clone, Default)]
pub struct FpsMeter {
    from: Option<i64>,
    counted: u32,
}

impl FpsMeter {
    /// Counts the frame at `ts`. Returns the rate when it completes a second.
    pub fn count(&mut self, ts: i64) -> Option<f32> {
        let from = *self.from.get_or_insert(ts);
        self.counted += 1;
        if ts - from < TICKS_PER_S {
            return None;
        }
        // The frame at `from` belongs to the second before, so `counted - 1` gaps span `ts - from`.
        let fps = (self.counted - 1) as f64 * TICKS_PER_S as f64 / (ts - from) as f64;
        self.from = Some(ts);
        self.counted = 1;
        Some(fps as f32)
    }
}

/// Captured sound, kept by when it was heard.
///
/// Windows hands over nothing at all while the PC is silent, so sound can't be placed by counting it. Every packet
/// says when it was played, on the clock the pictures use, and goes exactly there; what nothing was heard for is
/// silence. 16-bit stereo, counted in sample frames since that clock's zero.
#[derive(Debug)]
pub struct SoundTrack {
    rate: i64,
    data: VecDeque<[u8; SOUND_FRAME]>,
    /// The sample frame `data` starts at. Nothing from before it is wanted any more.
    from: i64,
    /// Sample frames that came after their time had been written.
    late: u64,
}

/// Bytes in a sample frame: 16-bit stereo.
pub const SOUND_FRAME: usize = 4;
/// The most that is kept when nobody takes it, in seconds.
const SOUND_KEPT_S: i64 = 2;
/// Sound this close to the packet before it belongs right behind it: timestamps wobble, and the sound card's clock
/// isn't exactly the PC's. In 1/100 s.
const SOUND_SLACK: i64 = 1;

impl SoundTrack {
    pub fn new(rate: u32) -> Self {
        Self { rate: rate as i64, data: VecDeque::new(), from: 0, late: 0 }
    }

    /// The sample frame at `ticks`.
    pub fn frame_at(&self, ticks: i64) -> i64 {
        (ticks as i128 * self.rate as i128 / TICKS_PER_S as i128) as i64
    }

    /// Adds sound first heard at `ticks`, or right after the last when Windows couldn't say.
    pub fn push(&mut self, ticks: Option<i64>, pcm: &[u8]) {
        let (frames, _) = pcm.as_chunks::<SOUND_FRAME>();
        let end = self.from + self.data.len() as i64;
        let off = ticks.map_or(0, |t| self.frame_at(t) - end);
        let mut skip = 0;
        if off > self.rate * SOUND_KEPT_S {
            self.data.clear();
            self.from = end + off;
        } else if off > self.rate * SOUND_SLACK / 100 {
            self.data.extend(std::iter::repeat_n([0; SOUND_FRAME], off as usize));
        } else if off < -self.rate * SOUND_SLACK / 100 {
            skip = (-off as usize).min(frames.len());
            if self.data.is_empty() {
                self.late += skip as u64;
            }
        }
        self.data.extend(&frames[skip..]);
        let excess = self.data.len().saturating_sub((self.rate * SOUND_KEPT_S) as usize);
        self.data.drain(..excess);
        self.from += excess as i64;
    }

    /// The `count` sample frames up to frame `end`, silent where nothing was heard. Forgets everything before `end`.
    pub fn take(&mut self, end: i64, count: usize) -> Vec<u8> {
        let mut pcm = vec![0; count * SOUND_FRAME];
        let start = end - count as i64;
        let known = (end - self.from).clamp(0, self.data.len() as i64);
        for (i, frame) in self.data.drain(..known as usize).enumerate() {
            // Older than what was asked for: the PC slept, or sound was off.
            let Ok(at) = usize::try_from(self.from + i as i64 - start) else { continue };
            pcm[at * SOUND_FRAME..][..SOUND_FRAME].copy_from_slice(&frame);
        }
        self.from = self.from.max(end);
        pcm
    }

    /// Sample frames lost since the last call because they came too late.
    pub fn take_late(&mut self) -> u64 {
        std::mem::take(&mut self.late)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(pid: u32, fps: u32) -> CaptureNow {
        CaptureNow { running: true, ended: false, pid: Some(pid), fps }
    }
    const IDLE: CaptureNow = CaptureNow { running: false, ended: false, pid: None, fps: 0 };

    #[test]
    fn capture_runs_only_while_a_game_and_replay_or_a_recording_want_it() {
        assert_eq!(plan_capture(IDLE, None, 60, true, false), CapturePlan::default(), "no game");
        assert_eq!(plan_capture(IDLE, Some(7), 60, false, false), CapturePlan::default(), "replay off");
        assert_eq!(plan_capture(IDLE, Some(7), 60, true, false), CapturePlan { stop: None, start: true });
        assert_eq!(plan_capture(IDLE, Some(7), 60, false, true), CapturePlan { stop: None, start: true }, "record");
        assert_eq!(plan_capture(running(7, 60), Some(7), 60, true, false), CapturePlan::default(), "keeps running");
        assert_eq!(
            plan_capture(running(7, 60), Some(7), 60, false, false),
            CapturePlan { stop: Some(StopReason::NotWanted), start: false }
        );
        assert_eq!(
            plan_capture(running(7, 60), None, 60, true, false),
            CapturePlan { stop: Some(StopReason::OtherGame), start: false },
            "the game quit"
        );
    }

    #[test]
    fn capture_restarts_for_another_game_an_ended_thread_or_a_new_frame_rate() {
        let restart = |stop| CapturePlan { stop: Some(stop), start: true };
        assert_eq!(plan_capture(running(7, 60), Some(9), 60, true, false), restart(StopReason::OtherGame));
        let ended = CaptureNow { ended: true, ..running(7, 60) };
        assert_eq!(plan_capture(ended, Some(7), 60, true, false), restart(StopReason::Ended));
        assert_eq!(
            plan_capture(running(7, 60), Some(7), 144, true, false),
            restart(StopReason::FpsChanged { from: 60 })
        );
    }

    #[test]
    fn a_recording_keeps_its_frame_rate_until_it_ends() {
        assert_eq!(plan_capture(running(7, 60), Some(7), 144, true, true), CapturePlan::default());
        // Another game still ends it: the window it records is gone.
        assert_eq!(plan_capture(running(7, 60), Some(9), 144, true, true).stop, Some(StopReason::OtherGame));
    }

    #[test]
    fn a_segment_closes_when_asked_resized_or_full() {
        let s = TICKS_PER_S;
        assert!(segment_due(None, (1920, 1080), 0, false), "nothing open yet");
        let open = Some(((1920, 1080), 0));
        assert!(!segment_due(open, (1920, 1080), 3 * s, false));
        assert!(segment_due(open, (1920, 1080), 3 * s, true), "a save asked for it");
        assert!(segment_due(open, (1280, 720), 3 * s, false), "the window changed size");
        assert!(segment_due(open, (1920, 1080), 4 * s, false), "four seconds long");
    }

    #[test]
    fn fps_meter_reports_once_a_second() {
        let mut m = FpsMeter::default();
        // 50 FPS: a whole number of ticks apart.
        let step = TICKS_PER_S / 50;
        let rates: Vec<f32> = (0..=100).filter_map(|n| m.count(n * step)).collect();
        assert_eq!(rates.len(), 2, "two seconds of frames");
        for r in rates {
            assert!((r - 50.0).abs() < 0.01, "{r}");
        }
        // A picture that stands still for 3 s, then one frame: one report over the whole gap.
        let mut m = FpsMeter::default();
        assert_eq!(m.count(0), None);
        let r = m.count(3 * TICKS_PER_S).unwrap();
        assert!((r - 1.0 / 3.0).abs() < 0.01, "{r}");
    }

    #[test]
    fn a_screen_twice_as_fast_as_the_file_is_not_shown_late() {
        for jitter in [0, 10_000] {
            let mut c = SlotClock::new(30);
            let (mut sum, mut n, mut last) = (0.0, 0, None);
            for i in 0..6000i64 {
                let ts = i * TICKS_PER_S / 60 + (i * 7919 % 3 - 1) * jitter;
                if let Some(p) = c.place(ts) {
                    sum += (c.origin() + slot_ticks(p.slot, 30) - ts) as f64 / 10_000.0;
                    n += 1;
                    assert!(p.repeats == 0 && last.is_none_or(|l| i - l == 2 || n < 4), "every second picture");
                    last = Some(i);
                }
            }
            assert!((sum / n as f64).abs() < 3.0, "shown {} ms late on average", sum / n as f64);
        }
    }

    /// `n` sample frames, each with the value `v`.
    fn tone(v: u8, n: usize) -> Vec<u8> {
        vec![v; n * SOUND_FRAME]
    }

    /// How many sample frames in a row have which value.
    fn runs(pcm: &[u8]) -> Vec<(u8, usize)> {
        let mut out: Vec<(u8, usize)> = Vec::new();
        for f in pcm.chunks(SOUND_FRAME) {
            match out.last_mut() {
                Some((v, n)) if *v == f[0] => *n += 1,
                _ => out.push((f[0], 1)),
            }
        }
        out
    }

    #[test]
    fn sound_goes_where_it_was_heard_however_late_it_is_delivered() {
        let mut t = SoundTrack::new(48_000);
        let second = TICKS_PER_S;
        // Silence (nothing delivered), then a beep 1.5 s in.
        t.push(Some(second * 3 / 2), &tone(7, 480));
        assert_eq!(runs(&t.take(96_000, 48_000)), [(0, 24_000), (7, 480), (0, 23_520)]);
        // The same beep a second later, taken in video-slot pieces.
        t.push(Some(second * 5 / 2), &tone(7, 480));
        let mut pcm = Vec::new();
        for n in 1..=60 {
            pcm.extend(t.take(96_000 + n * 800, 800));
        }
        assert_eq!(runs(&pcm), [(0, 24_000), (7, 480), (0, 23_520)]);
        assert_eq!(t.take_late(), 0);
    }

    #[test]
    fn wobbling_timestamps_do_not_cut_into_the_sound() {
        let mut t = SoundTrack::new(48_000);
        let mut pcm = Vec::new();
        t.take(48_000, 0);
        for n in 0..500i64 {
            // 10 ms packets stamped up to 4 ms off.
            let wobble = (n * 7919 % 80_000) - 40_000;
            t.push(Some(TICKS_PER_S + n * 100_000 + wobble), &tone(1 + (n % 100) as u8, 480));
        }
        pcm.extend(t.take(48_000 + 500 * 480, 96_000));
        assert!(runs(&pcm).iter().all(|(v, n)| *v != 0 && *n == 480), "{:?}", &runs(&pcm)[..5]);
    }

    #[test]
    fn a_sound_card_with_its_own_idea_of_time_stays_in_step() {
        let mut t = SoundTrack::new(48_000);
        t.take(0, 0);
        // Its clock runs 0.1 % fast: 480 frames every 9.99 ms, for ten minutes.
        let mut worst = 0;
        for n in 0..60_000i64 {
            let at = n * 99_900;
            t.push(Some(at), &tone(1, 480));
            worst = worst.max((t.from + t.data.len() as i64 - 480 - t.frame_at(at)).abs());
            t.take(t.frame_at(at), 480);
        }
        assert!(worst <= 48_000 / 50, "{worst} sample frames off");
    }

    #[test]
    fn sound_that_comes_after_its_time_is_left_out_not_moved() {
        let mut t = SoundTrack::new(48_000);
        t.take(48_000, 800);
        // Heard from 0.95 s, delivered after 1 s was written: 50 ms of it are gone, the rest is in place.
        t.push(Some(TICKS_PER_S * 95 / 100), &tone(5, 4800));
        assert_eq!(t.take_late(), 2400);
        assert_eq!(runs(&t.take(52_800, 4800)), [(5, 2400), (0, 2400)]);
    }

    #[test]
    fn sound_nobody_takes_is_limited_and_a_long_sleep_costs_nothing() {
        let mut t = SoundTrack::new(48_000);
        for n in 0..1000i64 {
            t.push(Some(n * 100_000), &tone(1, 480));
        }
        assert_eq!(t.data.len(), 96_000);
        t.push(Some(TICKS_PER_S * 36_000), &tone(2, 480));
        assert_eq!(t.data.len(), 480, "ten hours later");
        assert_eq!(runs(&t.take(48_000 * 36_000 + 480, 800)), [(0, 320), (2, 480)]);
        t.push(None, &tone(3, 10));
        assert_eq!(runs(&t.take(48_000 * 36_000 + 490, 10)), [(3, 10)], "no timestamp: right behind the last");
    }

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
        let s = ClipSettings {
            replay_s: 45,
            save_hotkey: "alt+shift+r".into(),
            record_hotkey: "Alt+Shift+R".into(),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(s.replay_s, 30);
        assert_eq!(
            (s.save_hotkey.as_str(), s.record_hotkey.as_str()),
            ("Alt+Shift+R", "Alt+Shift+S"),
            "never the same hotkey"
        );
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

    /// Runs `seconds` of pictures at `hz`, each shifted by `jitter(n)` ticks, through a clock at `fps`. Returns the
    /// number of the picture in each slot.
    fn slots(fps: u32, hz: f64, seconds: f64, jitter: impl Fn(i64) -> i64) -> Vec<i64> {
        let mut clock = SlotClock::new(fps);
        let mut out: Vec<i64> = Vec::new();
        for n in 0..(hz * seconds) as i64 {
            let Some(p) = clock.place((n as f64 * TICKS_PER_S as f64 / hz) as i64 + jitter(n)) else { continue };
            let last = out.last().copied().unwrap_or(n);
            out.extend(std::iter::repeat_n(last, p.repeats as usize));
            assert_eq!(out.len() as i64, p.slot, "every slot is filled exactly once");
            out.push(n);
        }
        out
    }

    fn repeats(slots: &[i64]) -> usize {
        slots.windows(2).filter(|w| w[0] == w[1]).count()
    }

    #[test]
    fn the_file_has_the_chosen_rate_whatever_the_screen_does() {
        for (fps, hz) in [(30, 60.0), (60, 144.0), (120, 144.0), (60, 240.0), (50, 60.0), (144, 60.0), (60, 40.0)] {
            let got = slots(fps, hz, 10.0, |_| 0).len() as f64 / 10.0;
            assert!((got - fps as f64).abs() <= 1.0, "{fps} FPS on a {hz} Hz screen gave {got}");
        }
    }

    #[test]
    fn a_fast_enough_source_never_repeats() {
        for (fps, hz) in [(30, 60.0), (60, 60.0), (60, 144.0), (50, 60.0), (100, 144.0), (240, 240.0)] {
            assert_eq!(repeats(&slots(fps, hz, 10.0, |_| 0)), 0, "{fps} FPS on a {hz} Hz screen");
        }
        // Half the screen's rate takes exactly every other picture: the steadiest there is.
        let s = slots(30, 60.0, 10.0, |_| 0);
        assert!(s.windows(2).skip(1).all(|w| w[1] - w[0] == 2), "{:?}", &s[..10]);
    }

    #[test]
    fn jitter_and_drift_do_not_make_it_stutter() {
        // Pictures up to 2 ms early or late, on a screen at the file's own rate.
        let wobble = |n: i64| [0, 15_000, -20_000, 5_000, 20_000, -10_000][(n % 6) as usize];
        let s = slots(60, 60.0, 30.0, wobble);
        assert_eq!(repeats(&s), 0);
        assert!(s.windows(2).all(|w| w[1] - w[0] == 1), "nothing left out either");
        // A 59.94 Hz screen falls one picture behind every 16.7 s, so a minute has 3 or 4 repeats, not a flurry
        // each time the pictures pass the boundary between two slots.
        let s = slots(60, 59.94, 60.0, wobble);
        assert!(repeats(&s) <= 4, "{} repeats", repeats(&s));
        // A slightly fast screen leaves one out just as rarely.
        let s = slots(60, 60.06, 60.0, wobble);
        assert_eq!(repeats(&s), 0);
        assert!(s.windows(2).filter(|w| w[1] - w[0] > 1).count() <= 4);
    }

    #[test]
    fn a_slow_game_keeps_every_picture() {
        let s = slots(240, 60.0, 5.0, |_| 0);
        let held: Vec<usize> = s.chunk_by(|a, b| a == b).map(<[i64]>::len).collect();
        assert!(held[1..held.len() - 1].iter().all(|n| *n == 4), "each picture held for 4 slots: {held:?}");
        let s = slots(60, 40.0, 5.0, |_| 0);
        let mut seen = s.clone();
        seen.dedup();
        assert_eq!(seen.len(), 200, "all 40 a second are in the file");
    }

    #[test]
    fn a_still_picture_fills_its_slots_once() {
        let mut c = SlotClock::new(60);
        assert_eq!(c.fill_until(50 * TICKS_PER_S), (0, 0), "nothing before the first picture");
        assert_eq!(c.place(1_000), Some(Placed { slot: 0, repeats: 0 }));
        let (first, count) = c.fill_until(1_000 + 2 * TICKS_PER_S);
        assert_eq!((first, count), (1, 120), "two seconds standing still");
        assert_eq!(c.fill_until(1_000 + 2 * TICKS_PER_S), (121, 0), "not twice");
        assert_eq!(c.place(1_000 + 2 * TICKS_PER_S), None, "that moment is filled already");
        assert_eq!(c.place(1_000 + 2 * TICKS_PER_S + 166_667), Some(Placed { slot: 121, repeats: 0 }));
    }

    #[test]
    fn a_sleeping_pc_is_cut_out_of_the_file() {
        let hour = 3600 * TICKS_PER_S;
        let mut c = SlotClock::new(60);
        c.place(0);
        assert_eq!(c.place(hour), Some(Placed { slot: 1, repeats: 0 }));
        assert_eq!(c.place(hour + 166_667), Some(Placed { slot: 2, repeats: 0 }), "and goes on evenly");
        let mut c = SlotClock::new(60);
        c.place(0);
        assert!(c.fill_until(hour).1 <= 1);
    }

    #[test]
    fn a_resized_window_keeps_its_shape_in_the_file() {
        assert_eq!(fit((1920, 1080), (1920, 1080)), (0, 0, 1920, 1080));
        assert_eq!(fit((1280, 720), (1920, 1080)), (0, 0, 1920, 1080), "same shape fills the picture");
        assert_eq!(fit((1600, 1200), (1920, 1080)), (240, 0, 1680, 1080), "bars at the sides");
        assert_eq!(fit((2560, 1080), (1920, 1080)), (0, 134, 1920, 944), "bars above and below");
        let (l, t, r, b) = fit((1, 5000), (1920, 1080));
        assert!(l >= 0 && t >= 0 && r > l && b > t && r <= 1920 && b <= 1080);
    }

    #[test]
    fn the_queue_fits_in_video_memory() {
        assert_eq!(pool_size(1920, 1080, 60), 12);
        assert_eq!(pool_size(1920, 1080, 30), 8);
        assert_eq!(pool_size(3840, 2160, 240), 21);
        assert_eq!(pool_size(15360, 8640, 240), 6, "never too few to work with");
    }

    #[test]
    fn slot_times_do_not_drift() {
        assert_eq!(slot_ticks(60 * 3600, 60), 3600 * TICKS_PER_S, "an hour is an hour");
        assert_eq!(slot_ticks(1, 60), 166_666);
        assert_eq!(slot_ticks(3, 60), 500_000);
    }
}
