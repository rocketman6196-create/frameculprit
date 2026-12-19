//! Clips: instant replay and manual recording of the game window.
//!
//! While a game runs and replay is on (or a recording is), Windows Graphics Capture delivers the game window's
//! frames (no injection; FrameCulprit's own overlay isn't in them). As many a second as Settings ask for (60 unless
//! changed, and never more than the screen shows) are copied (`picture`), laid on an even timeline (`SlotClock`) and
//! written by the GPU's H.264 encoder (`engine`, `file`), with system audio from WASAPI loopback:
//! - replay writes 4-second segment files and keeps just enough of them; "save" closes the current segment and joins
//!   the newest ones into one MP4 without re-encoding;
//! - a recording is one continuous file, started and stopped with its hotkey.
//!
//! Files go to `Videos\FrameCulprit` (or the folder chosen on the Recording page); segments live in the app's local
//! data folder.

mod audio;
mod engine;
mod file;
mod picture;
mod remux;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use frameculprit_core::clips::{self, CaptureNow, ClipQuality, ClipSettings, ClipStatus, ReplayRing, StopReason};
use frameculprit_core::diagnostics::file_timestamp;
use frameculprit_core::model::GameView;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};
use windows::Win32::Media::MediaFoundation::IMFDXGIDeviceManager;
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings,
    SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

use crate::win;
use audio::LoopbackCapture;
use engine::{Picture, Timeline};
use picture::Copier;

const TICKS_PER_S: f64 = clips::TICKS_PER_S as f64;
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
    /// Close the current segment as soon as the next is ready (a save is waiting for it).
    rotate: AtomicBool,
    /// The engine, and segments and recordings being completed on worker threads.
    pending: AtomicU32,
    ring: Mutex<ReplayRing>,
    seg_dir: PathBuf,
    seg_counter: AtomicU64,
    /// A recording to start at the next frame, and the request to stop the current one.
    record_to: Mutex<Option<PathBuf>>,
    stop_record: AtomicBool,
    /// The picture size while a recording runs: a file can't change its size when the window does.
    locked_size: Mutex<Option<(u32, u32)>>,
    /// Pictures lost because the encoder still had every texture, since the engine last looked.
    dropped: AtomicU32,
    /// Where the current recording starts and how far it has come, in ticks.
    recording: Mutex<Option<(i64, i64)>>,
    /// Taken last and never held while taking another lock: `note` is called while `Clips::inner` is held, so
    /// holding this while waiting for `inner` can stop both threads for good.
    saved: Mutex<Saved>,
    sound: audio::Sound,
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

/// Runs on the capture thread for every picture of the game window: copies it and hands it to the engine. Nothing
/// here may wait, because Windows has no other buffer to put the next picture in.
struct Recorder {
    s: Arc<Shared>,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    manager: IMFDXGIDeviceManager,
    timeline: Arc<Mutex<Timeline>>,
    /// Closing it (when the capture ends) ends the engine.
    engine: Sender<Picture>,
    /// The copier and the frame rate it was made for.
    copier: Option<(u32, Copier)>,
    copy_failed: bool,
}

// SAFETY: made and used on the capture thread only. `windows-capture` asks for `Send` because `CaptureControl` can
// hand out the handler, which is never done here; its Direct3D objects are free-threaded besides.
unsafe impl Send for Recorder {}

impl Recorder {
    /// The copier for a window of `from` pixels, made again when the window or the file size changes.
    fn copier(&mut self, from: (u32, u32), to: (u32, u32), fps: u32) -> Result<&Copier, String> {
        if !self.copier.as_ref().is_some_and(|(at, c)| *at == fps && c.fits(from, to)) {
            log::debug!("clips: {}x{} window into {}x{} pictures", from.0, from.1, to.0, to.1);
            let new = Copier::new(&self.device, &self.context, &self.manager, from, to, fps);
            self.copier = Some((fps, new.map_err(|e| e.to_string())?));
        }
        self.copier.as_ref().map(|(_, c)| c).ok_or_else(|| "no copier".into())
    }

    fn take(&mut self, frame: &Frame) -> Result<(), String> {
        let ts = frame.timestamp().map_err(|e| e.to_string())?.Duration;
        let from = (frame.width(), frame.height());
        let locked = self.s.locked_size.lock().ok().and_then(|l| *l);
        let size = locked.unwrap_or((clips::even(from.0), clips::even(from.1)));
        let timeline = self.timeline.clone();
        // Held until the picture is queued, so the engine doesn't fill its slot in the meantime.
        let mut t = timeline.lock().map_err(|e| e.to_string())?;
        let epoch = t.epoch;
        let copier = self.copier(from, size, t.fps)?;
        let Some(sample) = copier.free() else {
            self.s.dropped.fetch_add(1, Ordering::Relaxed);
            return Ok(());
        };
        let Some(placed) = t.clock.place(ts) else { return Ok(()) };
        copier.copy(frame.as_raw_texture(), &sample).map_err(|e| e.to_string())?;
        // The engine only goes away when this capture does.
        let origin = t.clock.origin();
        let _ = self.engine.send(Picture { sample: picture::Shared(sample), size, ts, placed, origin, epoch });
        Ok(())
    }
}

impl GraphicsCaptureApiHandler for Recorder {
    type Flags = Arc<Shared>;
    type Error = String;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let s = ctx.flags;
        let fps = s.fps.load(Ordering::Relaxed);
        remux::start_media_foundation()?;
        let manager = picture::device_manager(&ctx.device).map_err(|e| e.to_string())?;
        let timeline = Arc::new(Mutex::new(Timeline::new(fps)));
        let (engine, pictures) = std::sync::mpsc::channel();
        engine::start(s.clone(), timeline.clone(), manager.clone(), pictures)?;
        log::debug!("clip capture thread ready at {fps} FPS");
        Ok(Self {
            s,
            device: ctx.device,
            context: ctx.device_context,
            manager,
            timeline,
            engine,
            copier: None,
            copy_failed: false,
        })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        if !self.s.capturing.load(Ordering::Relaxed) {
            control.stop();
            return Ok(());
        }
        if let Err(e) = self.take(frame)
            && !std::mem::replace(&mut self.copy_failed, true)
        {
            log::warn!("a picture of the game couldn't be copied: {e}");
            self.s.note(None, Some(format!("The graphics card couldn't copy the game's picture ({e}).")));
        }
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.s.capturing.store(false, Ordering::Relaxed);
        Ok(())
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
                locked_size: Mutex::new(None),
                dropped: AtomicU32::new(0),
                recording: Mutex::new(None),
                saved: Mutex::new(Saved::default()),
                sound: Arc::new(Mutex::new(clips::SoundTrack::new(audio::SAMPLE_RATE))),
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

        let fps = cfg.fps.clamp(clips::MIN_FPS, clips::MAX_FPS);
        let now = CaptureNow {
            running: i.control.is_some(),
            ended: i.control.as_ref().is_some_and(|c| c.is_finished()),
            pid: i.game.as_ref().map(|g| g.pid),
            fps: i.fps,
        };
        let plan = clips::plan_capture(now, game.map(|g| g.pid), fps, cfg.replay, self.recording());
        if let Some(reason) = plan.stop {
            if let StopReason::FpsChanged { from } = reason {
                log::info!("clip frame rate changed from {from} to {fps}: restarting capture");
            }
            self.stop_capture(&mut i);
        }
        i.game = game.cloned();
        if let (true, Some(g)) = (plan.start, game) {
            self.start_capture(&mut i, g, cfg.audio, fps);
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
        // Windows may deliver frames twice as often as the chosen rate and no more: the timeline needs pictures close
        // to its slots to pick from (a 144 Hz screen recorded at 60), and the rest would only be copied to be
        // dropped.
        let min_update = Duration::from_nanos(clips::slot_ticks(1, fps) as u64 * 100 / 2);
        // Each option exists only on newer Windows, and asking for one the system lacks fails the whole capture:
        // hiding the yellow border needs Windows 11, the update interval Windows 11 24H2, hiding the cursor
        // Windows 10 2004. Without them the capture still works (the timeline leaves out the pictures that are too many).
        let supported = |f: fn() -> Result<bool, windows_capture::graphics_capture_api::Error>| f().unwrap_or(false);
        use windows_capture::graphics_capture_api::GraphicsCaptureApi as Api;
        let settings = Settings::new(
            Window::from_raw_hwnd(hwnd.0),
            if supported(Api::is_cursor_settings_supported) {
                CursorCaptureSettings::WithoutCursor
            } else {
                CursorCaptureSettings::Default
            },
            if supported(Api::is_border_settings_supported) {
                DrawBorderSettings::WithoutBorder
            } else {
                DrawBorderSettings::Default
            },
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
                i.audio = audio_on.then(|| LoopbackCapture::start(self.s.sound.clone()));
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
        self.s.dropped.store(0, Ordering::Relaxed);
        self.s.rotate.store(false, Ordering::Release);
        i.audio = None;
        if let Some(c) = i.control.take() {
            let _ = c.stop();
        }
        // The engine ends with the capture and completes its files; wait for them, then drop the replay files.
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
        let (game, folder) =
            self.inner.lock().map(|i| (i.game.as_ref().map(|g| g.name.clone()), i.folder.clone())).unwrap_or_default();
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
        Ok(dir.join(format!(
            "{}.mp4",
            frameculprit_core::csv::file_stem(game.as_deref().unwrap_or("Game"), &stamp, kind)
        )))
    }

    /// The replay hotkey: saves the last `replay_s` seconds. Blocks for a moment, so call it off the UI thread.
    pub fn save_replay(&self) -> Result<String, String> {
        if !self.s.capturing.load(Ordering::Relaxed) || !self.s.replay_on.load(Ordering::Relaxed) {
            return Err(
                "Instant replay isn't running. Turn it on from the Recording page; it records while a game runs."
                    .into(),
            );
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
        let parts: Vec<String> =
            self.s.ring.lock().map(|r| r.last(want)).unwrap_or_default().into_iter().map(|s| s.path).collect();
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
        log::info!(
            "record hotkey: recording now {}, game {}",
            self.recording(),
            game.map_or("none", |g| g.exe.as_str())
        );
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
        // Each lock on its own: `saved` is let go before `inner` is taken (see `Shared::saved`).
        let (path, ms, message) =
            self.s.saved.lock().map(|s| (s.path.clone(), s.ms, s.message.clone())).unwrap_or_default();
        let pid = self.inner.lock().ok().and_then(|i| i.game.as_ref().map(|g| g.pid));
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
            screen_hz: win::display::refresh_hz(pid.and_then(win::gamewindow::main_window)),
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
        if let Ok(mut i) = self.inner.lock()
            && i.control.is_some()
        {
            self.stop_capture(&mut i);
        }
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{RecvTimeoutError, channel};

    use super::*;
    use frameculprit_core::games::GameSource;

    /// Pressing Record while the collector asks for the status, as happens once a second: the two took `inner` and
    /// `saved` in opposite orders, so now and then both waited for each other for good.
    ///
    /// Needs a screen, a graphics card that encodes H.264 and the stand-in game:
    /// `cargo build --example test-window`, then `cargo test --lib clips -- --ignored`.
    #[test]
    #[ignore]
    fn pressing_record_never_stops_the_collector() {
        const PRESSES: u32 = 60;
        let exe = std::env::current_exe().unwrap();
        let window = exe.parent().unwrap().with_file_name("examples").join("test-window.exe");
        let mut window = std::process::Command::new(window)
            .args(["--size", "320x180", "--seconds", "120"])
            .spawn()
            .expect("build it first: cargo build --example test-window");
        let dir = std::env::temp_dir().join(format!("frameculprit-record-test-{}", std::process::id()));
        let game = GameView {
            name: "Test".into(),
            exe: "test-window.exe".into(),
            pid: window.id(),
            detected_at_ms: 0.0,
            source: GameSource::Custom,
        };
        let cfg = ClipSettings {
            audio: false,
            folder: Some(dir.join("out").to_string_lossy().into_owned()),
            ..Default::default()
        };
        while win::gamewindow::main_window(game.pid).is_none() {
            assert!(window.try_wait().unwrap().is_none(), "the test window closed");
            std::thread::sleep(Duration::from_millis(20));
        }

        // On threads that are left behind when they get stuck, so a failure is reported instead of hanging here.
        let clips = Arc::new(Clips::new(dir.join("replay")));
        // Knows the folder before the first press, so nothing lands in the user's Videos.
        clips.update(None, &cfg);
        let done = Arc::new(AtomicBool::new(false));
        let (alive, heard) = channel();
        {
            let (clips, done, game, cfg, alive) =
                (clips.clone(), done.clone(), game.clone(), cfg.clone(), alive.clone());
            std::thread::spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    clips.status(&cfg, None);
                    clips.update(Some(&game), &cfg);
                    let _ = alive.send(("collector", 0));
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
        }
        {
            let (clips, done, game, cfg) = (clips.clone(), done.clone(), game.clone(), cfg.clone());
            std::thread::spawn(move || {
                for n in 1..=PRESSES {
                    clips.toggle_record(Some(&game), &cfg).unwrap();
                    // Short and longer recordings, some stopped before their first picture.
                    std::thread::sleep(Duration::from_millis(u64::from(n * 37 % 300)));
                    let _ = alive.send(("record", n));
                }
                done.store(true, Ordering::Relaxed);
            });
        }
        let (mut presses, mut ticks) = (0, 0);
        let end = loop {
            match heard.recv_timeout(Duration::from_secs(12)) {
                Ok(("record", n)) => presses = n,
                Ok(_) => ticks += 1,
                Err(e) => break e,
            }
        };
        if end == RecvTimeoutError::Disconnected {
            clips.shutdown();
        }
        let _ = window.kill();
        let _ = window.wait();
        let files = std::fs::read_dir(dir.join("out")).map_or(0, |d| d.count());
        let _ = std::fs::remove_dir_all(&dir);
        eprintln!("{presses} presses, {ticks} collector ticks, {files} recordings");
        assert_eq!(end, RecvTimeoutError::Disconnected, "stuck after {presses} presses and {ticks} collector ticks");
        assert_eq!(presses, PRESSES);
        assert!(files > 0, "nothing was recorded");
    }
}
