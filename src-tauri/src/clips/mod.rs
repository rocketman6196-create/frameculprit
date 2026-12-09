//! Clips: instant replay and manual recording of the game window.
//!
//! While a game runs and replay is on (or a recording is), Windows Graphics Capture delivers the game window's
//! frames (no injection; FrameCulprit's own overlay isn't in them). As many a second as Settings ask for (60 unless
//! changed, and never more than the screen shows) go to the GPU's H.264 encoder through Windows' MediaTranscoder,
//! with system audio from WASAPI loopback:
//! - replay writes 4-second segment files and keeps just enough of them; "save" closes the current segment and joins
//!   the newest ones into one MP4 without re-encoding;
//! - a recording is one continuous file, started and stopped with its hotkey.
//!
//! Files go to `Videos\FrameCulprit` (or the folder in Settings); segments live in the app's local data folder.

mod audio;
mod remux;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use frameculprit_core::clips::{self, ClipQuality, ClipSettings, ClipStatus, FramePacer, ReplayRing, Segment};
use frameculprit_core::diagnostics::file_timestamp;
use frameculprit_core::model::GameView;
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::encoder::{AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder, VideoSettingsSubType};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings,
    SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

use crate::win;
use audio::{AudioBuffer, LoopbackCapture};

const TICKS_PER_S: f64 = 10_000_000.0;
/// `capture_fps` older than this means no frame has come since: the picture stands still.
const FPS_STALE_MS: f64 = 2500.0;

#[derive(Default)]
struct Saved {
    path: Option<String>,
    ms: Option<f64>,
    message: Option<String>,
}

/// State the capture thread and the rest of FrameCulprit share.
struct Shared {
    capturing: AtomicBool,
    replay_on: AtomicBool,
    audio_on: AtomicBool,
    quality: Mutex<ClipQuality>,
    /// Frames per second of the capture that is running: what Settings asked for when it started, or 60 if the
    /// encoder refused that.
    fps: AtomicU32,
    /// Frames encoded in the last second (an `f32`'s bits) and when that was measured (Unix ms).
    encoded_fps: AtomicU32,
    encoded_at_ms: AtomicU64,
    replay_s: AtomicU32,
    /// Close the current segment at the next frame (a save is waiting for it).
    rotate: AtomicBool,
    /// Segments and recordings being finalised on worker threads.
    pending: AtomicU32,
    ring: Mutex<ReplayRing>,
    seg_dir: PathBuf,
    seg_counter: AtomicU64,
    /// A recording to start at the next frame, and the request to stop the current one.
    record_to: Mutex<Option<PathBuf>>,
    stop_record: AtomicBool,
    /// Capture timestamp (ticks) where the current recording started, and the latest frame's.
    recording: Mutex<Option<(i64, i64)>>,
    saved: Mutex<Saved>,
    audio: Arc<AudioBuffer>,
}

impl Shared {
    fn note(&self, path: Option<String>, message: Option<String>) {
        if let Ok(mut s) = self.saved.lock() {
            if path.is_some() {
                s.path = path;
                s.ms = Some(now_ms());
            }
            s.message = message;
        }
    }
}

/// One second of silence, written as often as a pause needs.
const SILENCE_FRAMES: usize = audio::SAMPLE_RATE as usize;
static SILENCE: [u8; SILENCE_FRAMES * audio::BLOCK_ALIGN] = [0; SILENCE_FRAMES * audio::BLOCK_ALIGN];
/// The most audio taken from the loopback buffer for one frame. The buffer never holds more than two seconds.
const MAX_TAKE_FRAMES: u64 = audio::SAMPLE_RATE as u64 * 2;
/// How much audio from before a file's first frame goes into that file: a tenth of a second.
const FIRST_FRAME_AUDIO_BYTES: usize = audio::SAMPLE_RATE as usize / 10 * audio::BLOCK_ALIGN;

/// The system audio that goes with one video frame.
struct DueAudio {
    /// Sample frames of silence that come first: the part of a pause longer than the loopback buffer holds.
    silence_frames: u64,
    /// What loopback captured, padded with silence where nothing played.
    pcm: Vec<u8>,
}

/// Splits the audio due for a frame into leading silence and what to take from the loopback buffer.
fn split_due(frames: u64) -> (u64, usize) {
    let take = frames.min(MAX_TAKE_FRAMES);
    (frames - take, take as usize)
}

/// One MP4 being written.
struct Enc {
    enc: VideoEncoder,
    path: PathBuf,
    size: (u32, u32),
    fps: u32,
    first_ts: i64,
    last_ts: i64,
}

impl Enc {
    fn new(path: &Path, size: (u32, u32), quality: ClipQuality, audio_on: bool, first_ts: i64, fps: u32) -> Result<Self, String> {
        let video = VideoSettingsBuilder::new(size.0, size.1)
            .sub_type(VideoSettingsSubType::H264)
            .bitrate(clips::bitrate(size.0, size.1, fps, quality))
            .frame_rate(fps);
        let audio = AudioSettingsBuilder::new().disabled(!audio_on);
        let enc = VideoEncoder::new(video, audio, ContainerSettingsBuilder::new(), path).map_err(|e| e.to_string())?;
        Ok(Self { enc, path: path.to_owned(), size, fps, first_ts, last_ts: first_ts })
    }

    fn send(&mut self, frame: &Frame, ts: i64, audio: Option<&DueAudio>) -> Result<(), String> {
        if let Some(audio) = audio {
            if ts == self.first_ts {
                // This file starts at this frame: only the audio right before it belongs here, not a pause that
                // ended before the file began.
                let keep = audio.pcm.len().min(FIRST_FRAME_AUDIO_BYTES);
                let tail = &audio.pcm[audio.pcm.len() - keep..];
                if !tail.is_empty() {
                    self.enc.send_audio_buffer(tail, 0).map_err(|e| e.to_string())?;
                }
            } else {
                // A pause on screen (nothing changed, so no frames) is this much silence. It is written a second
                // at a time from one shared block, never allocated whole: ten minutes would be over 100 MB.
                let mut left = audio.silence_frames;
                while left > 0 {
                    let n = left.min(SILENCE_FRAMES as u64) as usize;
                    self.enc.send_audio_buffer(&SILENCE[..n * audio::BLOCK_ALIGN], 0).map_err(|e| e.to_string())?;
                    left -= n as u64;
                }
                if !audio.pcm.is_empty() {
                    self.enc.send_audio_buffer(&audio.pcm, 0).map_err(|e| e.to_string())?;
                }
            }
        }
        self.enc.send_frame(frame).map_err(|e| e.to_string())?;
        self.last_ts = ts;
        Ok(())
    }

    fn duration_s(&self) -> f64 {
        (self.last_ts - self.first_ts) as f64 / TICKS_PER_S + 1.0 / self.fps as f64
    }
}

/// Runs on the capture thread for every frame of the game window.
struct Recorder {
    s: Arc<Shared>,
    seg: Option<Enc>,
    rec: Option<Enc>,
    /// The frame rate of every file this capture writes, and which frames that leaves out.
    fps: u32,
    pacer: FramePacer,
    /// Where the second being counted for `encoded_fps` started, and the frames encoded in it.
    counting_from: Option<i64>,
    counted: u32,
    audio_start: Option<i64>,
    audio_drained: u64,
    /// Frames delivered and encoded since the last heartbeat log line.
    seen: u64,
    sent: u64,
    heartbeat: std::time::Instant,
}

impl Recorder {
    /// System audio due up to `ts`: what loopback captured, padded with silence when nothing played.
    fn audio_until(&mut self, ts: i64) -> Option<DueAudio> {
        if !self.s.audio_on.load(Ordering::Relaxed) {
            return None;
        }
        let start = *self.audio_start.get_or_insert(ts);
        let due = ((ts - start).max(0) as f64 / TICKS_PER_S * audio::SAMPLE_RATE as f64) as u64;
        let frames = due.saturating_sub(self.audio_drained);
        self.audio_drained += frames;
        let (silence_frames, take) = split_due(frames);
        let mut pcm = self.s.audio.take(take);
        pcm.resize(take * audio::BLOCK_ALIGN, 0);
        Some(DueAudio { silence_frames, pcm })
    }

    /// Closes a segment on a worker thread and adds it to the replay ring.
    fn finish_segment(&self, seg: Enc) {
        let s = self.s.clone();
        s.pending.fetch_add(1, Ordering::AcqRel);
        std::thread::spawn(move || {
            let duration_s = seg.duration_s();
            let path = seg.path.clone();
            match seg.enc.finish() {
                Ok(()) if s.replay_on.load(Ordering::Relaxed) => {
                    let keep = s.replay_s.load(Ordering::Relaxed) as f64;
                    let dropped = s.ring.lock().map(|mut r| r.push(Segment { path: path.to_string_lossy().into(), duration_s }, keep));
                    for f in dropped.unwrap_or_default() {
                        let _ = std::fs::remove_file(f);
                    }
                }
                Ok(()) => {
                    let _ = std::fs::remove_file(&path);
                }
                Err(e) => {
                    log::warn!("replay segment failed: {e}");
                    let _ = std::fs::remove_file(&path);
                }
            }
            s.pending.fetch_sub(1, Ordering::AcqRel);
        });
    }

    /// Closes the recording on a worker thread and reports where it went.
    fn finish_recording(&self, rec: Enc) {
        let s = self.s.clone();
        if let Ok(mut r) = s.recording.lock() {
            *r = None;
        }
        s.pending.fetch_add(1, Ordering::AcqRel);
        std::thread::spawn(move || {
            let path = rec.path.to_string_lossy().into_owned();
            match rec.enc.finish() {
                Ok(()) => {
                    log::info!("recording saved: {path}");
                    s.note(Some(path), None);
                }
                Err(e) => {
                    log::warn!("recording failed: {e}");
                    s.note(None, Some(format!("The recording couldn't be finished ({e}).")));
                }
            }
            s.pending.fetch_sub(1, Ordering::AcqRel);
        });
    }

    fn next_segment_path(&self) -> PathBuf {
        let n = self.s.seg_counter.fetch_add(1, Ordering::Relaxed);
        self.s.seg_dir.join(format!("segment-{n:06}.mp4"))
    }

    /// Opens a file at this capture's frame rate. An encoder that refuses a rate above 60 at this size gets 60
    /// for the rest of the capture, with a note saying so: a recording at 60 beats no recording.
    fn open(&mut self, path: &Path, size: (u32, u32), quality: ClipQuality, audio_on: bool, ts: i64) -> Result<Enc, String> {
        match Enc::new(path, size, quality, audio_on, ts, self.fps) {
            Err(e) if self.fps > clips::DEFAULT_FPS => {
                let asked = self.fps;
                log::warn!("the encoder refused {asked} FPS at {}x{}: {e}; falling back to {}", size.0, size.1, clips::DEFAULT_FPS);
                let enc = Enc::new(path, size, quality, audio_on, ts, clips::DEFAULT_FPS)?;
                self.fps = clips::DEFAULT_FPS;
                self.pacer = FramePacer::new(self.fps);
                self.s.fps.store(self.fps, Ordering::Relaxed);
                self.s.note(
                    None,
                    Some(format!(
                        "Your graphics card's video encoder refused {asked} FPS at {}\u{d7}{}, so this is recorded at {} FPS.",
                        size.0,
                        size.1,
                        clips::DEFAULT_FPS
                    )),
                );
                Ok(enc)
            }
            other => other,
        }
    }

    /// Counts a frame that goes to the encoder, and once a second publishes how many did.
    fn count(&mut self, ts: i64) {
        let from = *self.counting_from.get_or_insert(ts);
        self.counted += 1;
        if ts - from >= TICKS_PER_S as i64 {
            // The frame at `from` belongs to the second before, so `counted - 1` gaps span `ts - from`.
            let fps = (self.counted - 1) as f64 * TICKS_PER_S / (ts - from) as f64;
            self.s.encoded_fps.store((fps as f32).to_bits(), Ordering::Relaxed);
            self.s.encoded_at_ms.store(now_ms() as u64, Ordering::Relaxed);
            self.counting_from = Some(ts);
            self.counted = 1;
        }
    }
}

impl GraphicsCaptureApiHandler for Recorder {
    type Flags = Arc<Shared>;
    type Error = String;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let fps = ctx.flags.fps.load(Ordering::Relaxed);
        log::debug!("clip capture thread ready at {fps} FPS");
        Ok(Self {
            s: ctx.flags,
            seg: None,
            rec: None,
            fps,
            pacer: FramePacer::new(fps),
            counting_from: None,
            counted: 0,
            audio_start: None,
            audio_drained: 0,
            seen: 0,
            sent: 0,
            heartbeat: std::time::Instant::now(),
        })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        if !self.s.capturing.load(Ordering::Relaxed) {
            control.stop();
            return Ok(());
        }
        let ts = frame.timestamp().map_err(|e| e.to_string())?.Duration;
        self.seen += 1;
        if self.heartbeat.elapsed() >= Duration::from_secs(10) {
            log::debug!(
                "clips: {} frames in, {} encoded in 10 s; segment {:?}, recording {}",
                self.seen,
                self.sent,
                self.seg.as_ref().map(|e| e.path.file_name().map(|n| n.to_string_lossy().into_owned())),
                self.rec.is_some()
            );
            self.seen = 0;
            self.sent = 0;
            self.heartbeat = std::time::Instant::now();
        }
        if !self.pacer.take(ts) {
            return Ok(());
        }
        self.sent += 1;
        self.count(ts);
        let size = (clips::even(frame.width()), clips::even(frame.height()));
        let audio = self.audio_until(ts);
        let quality = self.s.quality.lock().map(|q| *q).unwrap_or(ClipQuality::Medium);
        let audio_on = self.s.audio_on.load(Ordering::Relaxed);

        // Replay segments.
        if self.s.replay_on.load(Ordering::Relaxed) {
            let rotate = self.s.rotate.swap(false, Ordering::AcqRel);
            let due = self.seg.as_ref().is_none_or(|e| {
                rotate || e.size != size || (ts - e.first_ts) as f64 / TICKS_PER_S >= clips::SEGMENT_S
            });
            if due {
                if let Some(old) = self.seg.take() {
                    self.finish_segment(old);
                }
                let path = self.next_segment_path();
                match self.open(&path, size, quality, audio_on, ts) {
                    Ok(e) => self.seg = Some(e),
                    Err(e) => self.s.note(None, Some(format!("Replay couldn't start the video encoder ({e})."))),
                }
            }
            if let Some(e) = self.seg.as_mut() {
                if let Err(err) = e.send(frame, ts, audio.as_ref()) {
                    log::warn!("replay frame: {err}");
                }
            }
        } else if let Some(old) = self.seg.take() {
            self.finish_segment(old);
        }

        // Manual recording.
        let start = self.s.record_to.lock().ok().and_then(|mut r| {
            let path = r.take()?;
            // Marked as recording before the request is cleared, with the request's lock still held: opening the
            // encoder can take half a second, and `Clips::update` (once a second) stops a capture that has
            // neither a request nor a recording. `Clips::recording` reads the two in this order.
            if let Ok(mut rec) = self.s.recording.lock() {
                *rec = Some((ts, ts));
            }
            Some(path)
        });
        if let Some(path) = start {
            match self.open(&path, size, quality, audio_on, ts) {
                Ok(e) => {
                    log::info!("recording to {} at {} FPS", path.display(), e.fps);
                    self.rec = Some(e);
                }
                Err(e) => {
                    if let Ok(mut rec) = self.s.recording.lock() {
                        *rec = None;
                    }
                    self.s.note(None, Some(format!("The recording couldn't start ({e}).")));
                }
            }
        }
        if self.s.stop_record.swap(false, Ordering::AcqRel) {
            if let Some(rec) = self.rec.take() {
                self.finish_recording(rec);
            }
        }
        if let Some(e) = self.rec.as_mut() {
            if let Err(err) = e.send(frame, ts, audio.as_ref()) {
                log::warn!("recording frame: {err}");
            }
            if let Ok(mut r) = self.s.recording.lock() {
                *r = Some((e.first_ts, ts));
            }
        }
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.s.capturing.store(false, Ordering::Relaxed);
        Ok(())
    }
}

impl Drop for Recorder {
    /// Capture stopped (game ended, replay turned off): save a recording in progress, close the last segment.
    fn drop(&mut self) {
        if let Some(rec) = self.rec.take() {
            self.finish_recording(rec);
        }
        if let Some(seg) = self.seg.take() {
            self.finish_segment(seg);
        }
    }
}

struct Inner {
    control: Option<CaptureControl<Recorder, String>>,
    audio: Option<LoopbackCapture>,
    game: Option<GameView>,
    folder: Option<String>,
    /// The frame rate Settings asked for when the running capture started.
    fps: u32,
}

pub struct Clips {
    s: Arc<Shared>,
    inner: Mutex<Inner>,
}

impl Clips {
    pub fn new(seg_dir: PathBuf) -> Self {
        let _ = std::fs::remove_dir_all(&seg_dir);
        let _ = std::fs::create_dir_all(&seg_dir);
        Self {
            s: Arc::new(Shared {
                capturing: AtomicBool::new(false),
                replay_on: AtomicBool::new(false),
                audio_on: AtomicBool::new(true),
                quality: Mutex::new(ClipQuality::Medium),
                fps: AtomicU32::new(clips::DEFAULT_FPS),
                encoded_fps: AtomicU32::new(0),
                encoded_at_ms: AtomicU64::new(0),
                replay_s: AtomicU32::new(30),
                rotate: AtomicBool::new(false),
                pending: AtomicU32::new(0),
                ring: Mutex::new(ReplayRing::default()),
                seg_dir,
                seg_counter: AtomicU64::new(0),
                record_to: Mutex::new(None),
                stop_record: AtomicBool::new(false),
                recording: Mutex::new(None),
                saved: Mutex::new(Saved::default()),
                audio: Arc::new(AudioBuffer::default()),
            }),
            inner: Mutex::new(Inner { control: None, audio: None, game: None, folder: None, fps: clips::DEFAULT_FPS }),
        }
    }

    /// A recording is running or asked for. The request is read first: the capture thread turns a request into a
    /// recording while it holds the request's lock, so there is no moment when this sees neither.
    fn recording(&self) -> bool {
        self.s.record_to.lock().is_ok_and(|r| r.is_some()) || self.s.recording.lock().is_ok_and(|r| r.is_some())
    }

    /// Once a second: starts capture when a game runs and replay (or a recording) wants it, stops it otherwise.
    pub fn update(&self, game: Option<&GameView>, cfg: &ClipSettings) {
        self.s.replay_on.store(cfg.replay, Ordering::Relaxed);
        self.s.audio_on.store(cfg.audio, Ordering::Relaxed);
        self.s.replay_s.store(cfg.replay_s, Ordering::Relaxed);
        if let Ok(mut q) = self.s.quality.lock() {
            *q = cfg.quality;
        }
        let Ok(mut i) = self.inner.lock() else { return };
        i.folder = cfg.folder.clone();

        // The capture thread ended by itself (window closed, an error): collect it.
        if i.control.as_ref().is_some_and(|c| c.is_finished()) {
            self.stop_capture(&mut i);
        }
        let same_game = i.game.as_ref().map(|g| g.pid) == game.map(|g| g.pid);
        if !same_game && i.control.is_some() {
            self.stop_capture(&mut i);
        }
        // A new frame rate needs a new capture: the parts of a replay must all come from one encoder setting. A
        // recording keeps the rate it started with; the change waits until it ends.
        let fps = cfg.fps.clamp(clips::MIN_FPS, clips::MAX_FPS);
        if i.control.is_some() && i.fps != fps && !self.recording() {
            log::info!("clip frame rate changed from {} to {fps}: restarting capture", i.fps);
            self.stop_capture(&mut i);
        }
        i.game = game.cloned();
        let wanted = game.is_some() && (cfg.replay || self.recording());
        if wanted && i.control.is_none() {
            if let Some(g) = game {
                self.start_capture(&mut i, g, cfg.audio, fps);
            }
        } else if !wanted && i.control.is_some() {
            self.stop_capture(&mut i);
        }
    }

    fn start_capture(&self, i: &mut Inner, game: &GameView, audio_on: bool, fps: u32) {
        let Some(hwnd) = win::gamewindow::main_window(game.pid) else {
            self.s.note(None, Some("FrameCulprit couldn't find the game's window to capture.".into()));
            return;
        };
        i.fps = fps;
        self.s.fps.store(fps, Ordering::Relaxed);
        self.s.encoded_fps.store(0, Ordering::Relaxed);
        self.s.encoded_at_ms.store(now_ms() as u64, Ordering::Relaxed);
        self.s.capturing.store(true, Ordering::Relaxed);
        // Windows may deliver frames twice as often as the chosen rate and no more: the pacer needs frames close to
        // its schedule to pick from (a 144 Hz screen recorded at 60), and the rest would only be copied to be
        // dropped.
        let min_update = Duration::from_nanos(FramePacer::new(fps).interval_ticks() as u64 * 100 / 2);
        // Each option exists only on newer Windows, and asking for one the system lacks fails the whole capture:
        // hiding the yellow border needs Windows 11, the update interval Windows 11 24H2, hiding the cursor
        // Windows 10 2004. Without them the capture still works (the pacer drops the frames that are too many).
        let supported = |f: fn() -> Result<bool, windows_capture::graphics_capture_api::Error>| f().unwrap_or(false);
        use windows_capture::graphics_capture_api::GraphicsCaptureApi as Api;
        let settings = Settings::new(
            Window::from_raw_hwnd(hwnd.0),
            if supported(Api::is_cursor_settings_supported) { CursorCaptureSettings::WithoutCursor } else { CursorCaptureSettings::Default },
            if supported(Api::is_border_settings_supported) { DrawBorderSettings::WithoutBorder } else { DrawBorderSettings::Default },
            SecondaryWindowSettings::Default,
            if supported(Api::is_minimum_update_interval_supported) {
                MinimumUpdateIntervalSettings::Custom(min_update)
            } else {
                MinimumUpdateIntervalSettings::Default
            },
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            self.s.clone(),
        );
        let started = Recorder::start_free_threaded(settings);
        match started {
            Ok(control) => {
                log::info!("clip capture started for {} at {fps} FPS", game.exe);
                i.control = Some(control);
                i.audio = audio_on.then(|| LoopbackCapture::start(self.s.audio.clone()));
                self.s.note(None, None);
            }
            Err(e) => {
                self.s.capturing.store(false, Ordering::Relaxed);
                log::warn!("clip capture failed: {e}");
                self.s.note(None, Some("Windows couldn't capture the game window. Exclusive fullscreen games may need borderless mode.".into()));
            }
        }
    }

    fn stop_capture(&self, i: &mut Inner) {
        self.s.capturing.store(false, Ordering::Relaxed);
        // A recording asked for (or asked to stop) as the game ended is moot; it mustn't carry over to the next game.
        if let Ok(mut r) = self.s.record_to.lock() {
            *r = None;
        }
        self.s.stop_record.store(false, Ordering::Release);
        self.s.rotate.store(false, Ordering::Release);
        i.audio = None;
        if let Some(c) = i.control.take() {
            let _ = c.stop();
        }
        // The capture thread's Drop finishes segments; wait for them, then drop the replay files.
        self.wait_pending(Duration::from_secs(10));
        for f in self.s.ring.lock().map(|mut r| r.clear()).unwrap_or_default() {
            let _ = std::fs::remove_file(f);
        }
        log::info!("clip capture stopped");
    }

    fn wait_pending(&self, max: Duration) {
        let until = std::time::Instant::now() + max;
        while self.s.pending.load(Ordering::Acquire) > 0 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn output_path(&self, kind: &str) -> Result<PathBuf, String> {
        let (game, folder) = self
            .inner
            .lock()
            .map(|i| (i.game.as_ref().map(|g| g.name.clone()), i.folder.clone()))
            .unwrap_or_default();
        let dir = match folder {
            Some(f) => {
                std::fs::create_dir_all(&f).map_err(|e| format!("Couldn't use the clips folder {f}: {e}"))?;
                PathBuf::from(f)
            }
            None => win::folders::videos()?,
        };
        if win::folders::free_bytes(&dir).is_some_and(|b| b < clips::MIN_FREE_BYTES) {
            return Err(format!("Less than 2 GB free on the drive with {}. Free some space first.", dir.display()));
        }
        let stamp = file_timestamp((now_ms() / 1000.0) as u64);
        Ok(dir.join(format!("{}.mp4", frameculprit_core::csv::file_stem(game.as_deref().unwrap_or("Game"), &stamp, kind))))
    }

    /// The replay hotkey: saves the last `replay_s` seconds. Blocks for a moment, so call it off the UI thread.
    pub fn save_replay(&self) -> Result<String, String> {
        if !self.s.capturing.load(Ordering::Relaxed) || !self.s.replay_on.load(Ordering::Relaxed) {
            return Err("Instant replay isn't running. Turn it on in Settings \u{2192} Recording; it records while a game runs.".into());
        }
        let out = self.output_path("replay")?;
        // Close the segment being written so the clip reaches up to now.
        self.s.rotate.store(true, Ordering::Release);
        let until = std::time::Instant::now() + Duration::from_secs(3);
        while self.s.rotate.load(Ordering::Acquire) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        self.wait_pending(Duration::from_secs(5));
        let want = self.s.replay_s.load(Ordering::Relaxed) as f64;
        let parts: Vec<String> = self.s.ring.lock().map(|r| r.last(want)).unwrap_or_default().into_iter().map(|s| s.path).collect();
        // Keep the parts from being rotated away while they're read.
        let copies: Vec<String> = parts
            .iter()
            .filter_map(|p| {
                let c = format!("{p}.save");
                std::fs::copy(p, &c).ok().map(|_| c)
            })
            .collect();
        let out_str = out.to_string_lossy().into_owned();
        let result = remux::join(&copies, &out_str);
        for c in copies {
            let _ = std::fs::remove_file(c);
        }
        match result {
            Ok(()) => {
                log::info!("replay saved: {out_str} ({} parts)", parts.len());
                self.s.note(Some(out_str.clone()), None);
                Ok(out_str)
            }
            Err(e) => {
                let _ = std::fs::remove_file(&out);
                self.s.note(None, Some(e.clone()));
                Err(e)
            }
        }
    }

    /// The record hotkey: starts a recording of the game, or stops the one in progress.
    pub fn toggle_record(&self, game: Option<&GameView>, cfg: &ClipSettings) -> Result<(), String> {
        log::info!("record hotkey: recording now {}, game {}", self.recording(), game.map_or("none", |g| g.exe.as_str()));
        if self.recording() {
            // Not started yet (no frame since the request): cancel it rather than make an empty file.
            if self.s.record_to.lock().ok().and_then(|mut r| r.take()).is_some() {
                return Ok(());
            }
            self.s.stop_record.store(true, Ordering::Release);
            return Ok(());
        }
        let game = game.ok_or("Start a game first: recording captures the game's window.")?;
        let path = self.output_path("recording")?;
        if let Ok(mut r) = self.s.record_to.lock() {
            *r = Some(path);
        }
        // Start capture now rather than at the next tick.
        self.update(Some(game), cfg);
        Ok(())
    }

    /// Clears the last saved clip or message from the dashboard.
    pub fn dismiss(&self) {
        self.s.note(None, None);
        if let Ok(mut s) = self.s.saved.lock() {
            s.path = None;
            s.ms = None;
        }
    }

    /// The newest saved clip, to show in Explorer.
    pub fn last_saved(&self) -> Option<String> {
        self.s.saved.lock().ok().and_then(|s| s.path.clone())
    }

    pub fn status(&self, cfg: &ClipSettings, hotkey_message: Option<String>) -> ClipStatus {
        let capturing = self.s.capturing.load(Ordering::Relaxed);
        // The request before the recording, as in `recording`.
        let asked = self.s.record_to.lock().is_ok_and(|r| r.is_some());
        let rec = self.s.recording.lock().ok().and_then(|r| *r);
        let saved = self.s.saved.lock();
        let (path, ms, message) = saved.as_ref().map(|s| (s.path.clone(), s.ms, s.message.clone())).unwrap_or_default();
        ClipStatus {
            replay_active: capturing && cfg.replay,
            replay_ready_s: self.s.ring.lock().map(|r| r.total_s().min(cfg.replay_s as f64) as f32).unwrap_or(0.0),
            recording: asked || rec.is_some(),
            recording_s: rec.map_or(0.0, |(a, b)| ((b - a) as f64 / TICKS_PER_S) as f32),
            fps: if capturing { self.s.fps.load(Ordering::Relaxed) } else { cfg.fps },
            capture_fps: capturing.then(|| {
                let fresh = now_ms() - self.s.encoded_at_ms.load(Ordering::Relaxed) as f64 <= FPS_STALE_MS;
                if fresh { f32::from_bits(self.s.encoded_fps.load(Ordering::Relaxed)) } else { 0.0 }
            }),
            last_saved: path,
            last_saved_ms: ms,
            message,
            save_hotkey: cfg.save_hotkey.clone(),
            record_hotkey: cfg.record_hotkey.clone(),
            hotkey_message,
        }
    }

    /// FrameCulprit is quitting: save a recording in progress.
    pub fn shutdown(&self) {
        if let Ok(mut i) = self.inner.lock() {
            if i.control.is_some() {
                self.stop_capture(&mut i);
            }
        }
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_a_long_pause_is_silence_counted_not_allocated() {
        // A frame's worth of audio is taken whole.
        assert_eq!(split_due(800), (0, 800));
        // Ten minutes without a frame: two seconds come from the loopback buffer (all it ever holds), and the
        // rest is a count of silent frames written from one shared second of silence.
        let ten_minutes = audio::SAMPLE_RATE as u64 * 600;
        let (silence, take) = split_due(ten_minutes);
        assert_eq!(take as u64, MAX_TAKE_FRAMES);
        assert_eq!(silence + take as u64, ten_minutes, "no audio time is lost, so sound stays in step with the picture");
        assert_eq!(SILENCE.len(), SILENCE_FRAMES * audio::BLOCK_ALIGN);
        assert_eq!(FIRST_FRAME_AUDIO_BYTES % audio::BLOCK_ALIGN, 0);
    }
}
