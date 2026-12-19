//! The thread that turns copied pictures and captured sound into files.
//!
//! The capture thread only copies each picture and goes back to Windows for the next ([`super::Recorder`]).
//! Everything slow is here or on threads of its own: opening an encoder (up to half a second), writing, closing.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use frameculprit_core::clips::{self, ClipQuality, FpsMeter, SEGMENT_S, Segment, SlotClock, TICKS_PER_S};
use windows::Win32::Media::MediaFoundation::{IMFDXGIDeviceManager, IMFSample};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

use super::file::VideoFile;
use super::{Shared, audio, now_ms, picture};
use crate::win;

/// Sound reaches us this much after the picture it belongs to, so pictures wait that long before they're written.
const SOUND_DELAY: Duration = Duration::from_millis(40);
/// With no new picture for this long, the picture stands still and is repeated.
const STILL_AFTER_TICKS: i64 = TICKS_PER_S / 5;
/// After an encoder failed to open, replay waits this long before it tries again.
const RETRY_AFTER: Duration = Duration::from_secs(5);
/// The share of pictures lost to a busy encoder that the user is told about.
const DROP_WARN_SHARE: f32 = 0.05;

/// The slots of the running capture, shared by the capture thread (which places pictures) and this one (which fills
/// the gaps when none come). Its lock is held while a picture is placed and queued, so the two never disagree.
pub struct Timeline {
    pub clock: SlotClock,
    pub fps: u32,
    /// Grows when the frame rate changes: slots from before mean something else.
    pub epoch: u32,
}

impl Timeline {
    pub fn new(fps: u32) -> Self {
        Self { clock: SlotClock::new(fps), fps, epoch: 0 }
    }
}

/// A picture of the game on its way into the files.
pub struct Picture {
    pub sample: picture::Shared<IMFSample>,
    pub size: (u32, u32),
    /// When it was on screen.
    pub ts: i64,
    pub placed: clips::Placed,
    /// When slot 0 is, on the clock of `ts`.
    pub origin: i64,
    pub epoch: u32,
}

/// A file whose encoder is being opened on its own thread.
struct Opening {
    path: PathBuf,
    size: (u32, u32),
    thread: JoinHandle<Result<picture::Shared<VideoFile>, String>>,
}

/// A file being written.
struct Open {
    file: VideoFile,
    path: PathBuf,
    size: (u32, u32),
    fps: u32,
    first: i64,
    /// Slots written.
    slots: i64,
}

impl Open {
    fn write(&mut self, sample: &IMFSample, slot: i64) -> Result<(), String> {
        self.file.picture(sample, slot - self.first).map_err(|e| e.to_string())?;
        self.slots = slot - self.first + 1;
        Ok(())
    }
}

pub struct Engine {
    s: Arc<Shared>,
    timeline: Arc<Mutex<Timeline>>,
    manager: IMFDXGIDeviceManager,
    fps: u32,
    epoch: u32,
    /// The newest picture, to repeat when no other comes.
    last: Option<(IMFSample, (u32, u32))>,
    seg: Option<Open>,
    /// The next replay segment, opened ahead of time so that changing over loses no picture.
    seg_next: Option<Opening>,
    retry_at: Option<Instant>,
    rec: Option<Open>,
    rec_next: Option<Opening>,
    /// New pictures a second, for `encoded_fps`.
    meter: FpsMeter,
    /// The slot sound has been taken up to.
    heard: Option<i64>,
    written: u32,
    heartbeat: Instant,
}

/// Starts the thread. It ends when the capture does (its end of `pictures` closes), with every file completed; until
/// then it counts as pending.
pub fn start(
    s: Arc<Shared>,
    timeline: Arc<Mutex<Timeline>>,
    manager: IMFDXGIDeviceManager,
    pictures: Receiver<Picture>,
) -> Result<(), String> {
    let (fps, epoch) = timeline.lock().map(|t| (t.fps, t.epoch)).map_err(|e| e.to_string())?;
    let manager = picture::Shared(manager);
    s.pending.fetch_add(1, Ordering::AcqRel);
    let shared = s.clone();
    let started = std::thread::Builder::new().name("clips-engine".into()).spawn(move || {
        let _com = ComThread::enter();
        // The whole wrapper moves into the thread, not just the pointer in it.
        let manager = manager;
        let mut engine = Engine {
            s: s.clone(),
            timeline,
            manager: manager.0,
            fps,
            epoch,
            last: None,
            seg: None,
            seg_next: None,
            retry_at: None,
            rec: None,
            rec_next: None,
            meter: FpsMeter::default(),
            heard: None,
            written: 0,
            heartbeat: Instant::now(),
        };
        engine.run(&pictures);
        engine.close();
        s.pending.fetch_sub(1, Ordering::AcqRel);
    });
    started.map(|_| ()).map_err(|e| {
        shared.pending.fetch_sub(1, Ordering::AcqRel);
        e.to_string()
    })
}

impl Engine {
    fn run(&mut self, pictures: &Receiver<Picture>) {
        loop {
            match pictures.recv_timeout(Duration::from_millis(50)) {
                Ok(p) => self.picture(p),
                Err(RecvTimeoutError::Timeout) => self.still(pictures),
                Err(RecvTimeoutError::Disconnected) => return,
            }
            for open in [self.seg.as_mut(), self.rec.as_mut()].into_iter().flatten() {
                open.file.release();
            }
            self.requests();
            self.report();
        }
    }

    fn picture(&mut self, p: Picture) {
        if p.epoch != self.epoch {
            return;
        }
        let age = Duration::from_millis((win::qpc::now_ms() - p.ts as f64 / 10_000.0).clamp(0.0, 1000.0) as u64);
        if let Some(wait) = SOUND_DELAY.checked_sub(age) {
            std::thread::sleep(wait);
        }
        if let Some((last, size)) = self.last.clone() {
            for slot in p.placed.slot - p.placed.repeats..p.placed.slot {
                self.slot(&last, size, slot, p.origin);
            }
        }
        if let Some(fps) = self.meter.count(p.ts) {
            self.s.encoded_fps.store(fps.to_bits(), Ordering::Relaxed);
            self.s.encoded_at_ms.store(now_ms() as u64, Ordering::Relaxed);
        }
        self.written += 1;
        self.slot(&p.sample.0, p.size, p.placed.slot, p.origin);
        self.last = Some((p.sample.0, p.size));
    }

    /// No picture came for a moment: if none is on its way either, time passes with the last one.
    fn still(&mut self, pictures: &Receiver<Picture>) {
        let timeline = self.timeline.clone();
        let Ok(mut t) = timeline.lock() else { return };
        if let Ok(p) = pictures.try_recv() {
            drop(t);
            return self.picture(p);
        }
        let now = (win::qpc::now_ms() * 10_000.0) as i64;
        let (first, count) = t.clock.fill_until(now - STILL_AFTER_TICKS);
        let origin = t.clock.origin();
        drop(t);
        if let Some((last, size)) = self.last.clone() {
            for slot in first..first + count {
                self.slot(&last, size, slot, origin);
            }
        }
    }

    /// Writes one slot of the timeline: the sound since the one before, then the picture.
    fn slot(&mut self, sample: &IMFSample, size: (u32, u32), slot: i64, origin: i64) {
        // First the sound: it was heard before this slot, so it belongs to the files open until now. A file that
        // starts at this slot gets the sound that comes after it.
        let sound = self.sound_until(slot, origin);
        let add_sound = |open: &mut Open| match open.slots {
            0 => Ok(()),
            _ => open.file.sound(&sound).map_err(|e| e.to_string()),
        };
        // A file that took one error takes nothing after it, so it ends there with what it has.
        let seg_sound = self.seg.as_mut().map_or(Ok(()), add_sound);
        self.change_segment(size, slot);
        let written = seg_sound.and_then(|()| self.seg.as_mut().map_or(Ok(()), |seg| seg.write(sample, slot)));
        if let Err(e) = written {
            log::warn!("replay stopped writing: {e}");
            self.retry_at = Some(Instant::now() + RETRY_AFTER);
            if let Some(seg) = self.seg.take() {
                self.finish_segment(seg);
            }
        }
        let Some(rec) = self.rec.as_mut().filter(|r| r.size == size) else { return };
        if rec.slots == 0 {
            rec.first = slot;
        }
        let written = add_sound(rec).and_then(|()| rec.write(sample, slot));
        let length = clips::slot_ticks(rec.slots, rec.fps);
        match written {
            Ok(()) => self.set_recording(Some((0, length))),
            Err(e) => {
                log::warn!("recording stopped writing: {e}");
                self.s.note(None, Some(format!("The recording stopped: the video encoder failed ({e}).")));
                self.stop_recording();
            }
        }
    }

    /// What was heard between the slot written last and `slot`, with silence where nothing played. `origin` is when
    /// slot 0 is.
    fn sound_until(&mut self, slot: i64, origin: i64) -> Vec<u8> {
        let from = self.heard.replace(slot).unwrap_or(slot);
        let Ok(mut sound) = self.s.sound.lock() else { return Vec::new() };
        let [from, until] = [from, slot].map(|n| sound.frame_at(clips::slot_ticks(n, self.fps)));
        let start = sound.frame_at(origin);
        sound.take(start + until, (until - from).max(0) as usize)
    }

    // ---------- Replay segments ----------

    /// Before `slot` is written: changes to the next segment when it's time and that one is ready. Until it is, the
    /// current one goes on, so a slow encoder start makes a longer segment, not a hole.
    fn change_segment(&mut self, size: (u32, u32), slot: i64) {
        let replay = self.s.replay_on.load(Ordering::Relaxed);
        // A segment has one size and can't go on when the window changes.
        if self.seg_next.as_ref().is_some_and(|n| !replay || n.size != size)
            && let Some(next) = self.seg_next.take()
        {
            discard(&self.s, next);
        }
        if self.seg.as_ref().is_some_and(|s| !replay || s.size != size)
            && let Some(old) = self.seg.take()
        {
            self.finish_segment(old);
        }
        if !replay {
            self.s.rotate.store(false, Ordering::Release);
            return;
        }
        let rotate = self.s.rotate.load(Ordering::Acquire);
        let age = self.seg.as_ref().map_or(0, |s| clips::slot_ticks(slot - s.first, s.fps));
        let due = clips::segment_due(self.seg.as_ref().map(|s| (s.size, 0)), size, age, rotate);
        let soon = due || age as f64 / TICKS_PER_S as f64 >= SEGMENT_S / 2.0;
        if self.seg_next.is_none() && soon && self.retry_at.is_none_or(|t| Instant::now() >= t) {
            let n = self.s.seg_counter.fetch_add(1, Ordering::Relaxed);
            let path = self.s.seg_dir.join(format!("segment-{n:06}.mp4"));
            self.seg_next = Some(self.open(path, size));
        }
        if !due || !self.seg_next.as_ref().is_some_and(|n| n.thread.is_finished()) {
            return;
        }
        let Some(next) = self.seg_next.take() else { return };
        match self.opened(next) {
            Ok(mut new) => {
                new.first = slot;
                if let Some(old) = self.seg.replace(new) {
                    self.finish_segment(old);
                }
                self.s.rotate.store(false, Ordering::Release);
                self.retry_at = None;
            }
            // At 60 FPS now; another is opened at the next picture.
            Err((_, e)) if self.fall_back(size, &e) => {}
            Err((_, e)) => {
                self.retry_at = Some(Instant::now() + RETRY_AFTER);
                self.s.note(None, Some(format!("Replay couldn't start the video encoder ({e}).")));
            }
        }
    }

    /// Completes a segment on a worker thread and adds it to the replay ring.
    fn finish_segment(&self, seg: Open) {
        let duration_s = seg.slots as f64 / seg.fps as f64;
        let path = seg.path.clone();
        finish(&self.s, seg, move |s, result| match result {
            Ok(()) if s.replay_on.load(Ordering::Relaxed) => {
                let keep = s.replay_s.load(Ordering::Relaxed) as f64;
                let dropped = s
                    .ring
                    .lock()
                    .map(|mut r| r.push(Segment { path: path.to_string_lossy().into(), duration_s }, keep));
                for f in dropped.unwrap_or_default() {
                    let _ = std::fs::remove_file(f);
                }
            }
            result => {
                if let Err(e) = result {
                    log::warn!("replay segment failed: {e}");
                }
                remove(&path);
            }
        });
    }

    // ---------- Recording ----------

    fn requests(&mut self) {
        // A recording starts with a picture, so there has to have been one to know its size.
        if self.rec.is_none()
            && self.rec_next.is_none()
            && let Some(size) = self.last.as_ref().map(|(_, size)| *size)
        {
            let path = self.s.record_to.lock().ok().and_then(|mut r| {
                let path = r.take()?;
                // Marked as recording before the request's lock is let go: `Clips::update` (once a second) stops a
                // capture that has neither a request nor a recording. `Clips::recording` reads them in this order.
                self.set_recording(Some((0, 0)));
                Some(path)
            });
            if let Some(path) = path {
                // A file keeps its size, so from here pictures come in this one, however the window changes.
                self.lock_size(Some(size));
                self.rec_next = Some(self.open(path, size));
            }
        }
        if self.rec_next.as_ref().is_some_and(|n| n.thread.is_finished())
            && let Some(next) = self.rec_next.take()
        {
            let size = next.size;
            match self.opened(next) {
                Ok(open) => {
                    log::info!("recording to {} at {} FPS", open.path.display(), open.fps);
                    self.rec = Some(open);
                }
                Err((path, e)) if self.fall_back(size, &e) => self.rec_next = Some(self.open(path, size)),
                Err((_, e)) => {
                    self.set_recording(None);
                    self.lock_size(None);
                    self.s.note(None, Some(format!("The recording couldn't start ({e}).")));
                }
            }
        }
        if self.s.stop_record.swap(false, Ordering::AcqRel) {
            self.stop_recording();
        }
    }

    fn stop_recording(&mut self) {
        self.lock_size(None);
        if let Some(next) = self.rec_next.take() {
            discard(&self.s, next);
        }
        self.set_recording(None);
        let Some(rec) = self.rec.take() else { return };
        let path = rec.path.clone();
        let empty = rec.slots == 0;
        finish(&self.s, rec, move |s, result| match result {
            // Stopped before its first picture: there is nothing to keep.
            _ if empty => remove(&path),
            Ok(()) => {
                let path = path.to_string_lossy().into_owned();
                log::info!("recording saved: {path}");
                s.note(Some(path), None);
            }
            Err(e) => {
                log::warn!("recording failed: {e}");
                s.note(None, Some(format!("The recording couldn't be finished ({e}).")));
            }
        });
    }

    fn set_recording(&self, to: Option<(i64, i64)>) {
        if let Ok(mut r) = self.s.recording.lock() {
            *r = to;
        }
    }

    fn lock_size(&self, to: Option<(u32, u32)>) {
        if let Ok(mut l) = self.s.locked_size.lock() {
            *l = to;
        }
    }

    // ---------- Encoders ----------

    /// Opens a file at this capture's frame rate, on a thread of its own.
    fn open(&self, path: PathBuf, size: (u32, u32)) -> Opening {
        let manager = picture::Shared(self.manager.clone());
        let quality = self.s.quality.lock().map(|q| *q).unwrap_or(ClipQuality::Medium);
        let with_audio = self.s.audio_on.load(Ordering::Relaxed);
        let (fps, to) = (self.fps, path.clone());
        let thread = std::thread::spawn(move || {
            let _com = ComThread::enter();
            let manager = manager;
            VideoFile::create(&to, &manager.0, size, fps, quality, with_audio)
                .map(picture::Shared)
                .map_err(|e| e.to_string())
        });
        Opening { path, size, thread }
    }

    /// The file an opening thread made, or its path and why there is none.
    fn opened(&self, o: Opening) -> Result<Open, (PathBuf, String)> {
        match o.thread.join().unwrap_or_else(|_| Err("the encoder thread stopped".into())) {
            Ok(file) => Ok(Open { file: file.0, path: o.path, size: o.size, fps: self.fps, first: 0, slots: 0 }),
            Err(e) => {
                remove(&o.path);
                Err((o.path, e))
            }
        }
    }

    /// An encoder that refuses a rate above 60 gets 60 for the rest of the capture, with a note saying so: a
    /// recording at 60 beats none. Not while another file is open or opening, which has the rate it started with.
    fn fall_back(&mut self, size: (u32, u32), error: &str) -> bool {
        let busy = self.seg.is_some() || self.rec.is_some() || self.seg_next.is_some() || self.rec_next.is_some();
        if self.fps <= clips::DEFAULT_FPS || busy {
            return false;
        }
        let asked = std::mem::replace(&mut self.fps, clips::DEFAULT_FPS);
        log::warn!("the encoder refused {asked} FPS at {}x{}: {error}; falling back to {}", size.0, size.1, self.fps);
        if let Ok(mut t) = self.timeline.lock() {
            *t = Timeline { epoch: t.epoch + 1, ..Timeline::new(self.fps) };
            self.epoch = t.epoch;
        }
        self.heard = None;
        self.meter = FpsMeter::default();
        self.s.fps.store(self.fps, Ordering::Relaxed);
        self.s.note(
            None,
            Some(format!(
                "Your graphics card's video encoder refused {asked} FPS at {}\u{d7}{}, so this is recorded at {} FPS.",
                size.0, size.1, self.fps
            )),
        );
        true
    }

    /// Every ten seconds: what came in, and whether the encoder kept up.
    fn report(&mut self) {
        if self.heartbeat.elapsed() < Duration::from_secs(10) {
            return;
        }
        let dropped = self.s.dropped.swap(0, Ordering::Relaxed);
        let late = self.s.sound.lock().map_or(0, |mut s| s.take_late());
        log::debug!(
            "clips: {} pictures in 10 s, {dropped} lost to a busy encoder; {} ms of sound too late; replay {}, \
             recording {}",
            self.written,
            late * 1000 / audio::SAMPLE_RATE as u64,
            self.seg.is_some(),
            self.rec.is_some()
        );
        if dropped > 0 && dropped as f32 >= (self.written + dropped) as f32 * DROP_WARN_SHARE {
            log::warn!("the video encoder can't keep up: {dropped} pictures lost in 10 s");
            self.s.note(
                None,
                Some(
                    "Your graphics card's video encoder can't keep up, so the video skips. Try a lower frame rate."
                        .into(),
                ),
            );
        }
        self.written = 0;
        self.heartbeat = Instant::now();
    }

    /// Capture stopped (the game ended, replay was turned off): completes what is open.
    fn close(&mut self) {
        self.stop_recording();
        if let Some(seg) = self.seg.take() {
            self.finish_segment(seg);
        }
        if let Some(next) = self.seg_next.take() {
            discard(&self.s, next);
        }
    }
}

/// Media Foundation's objects need their thread in the multithreaded apartment. Leaving it again matters: files are
/// opened and completed on short-lived threads, and each one that didn't leave kept a few handles for good.
struct ComThread(bool);

impl ComThread {
    fn enter() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for ComThread {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Completes a file on a thread of its own, then calls `done` with the result. Counted as pending until then.
fn finish(s: &Arc<Shared>, open: Open, done: impl FnOnce(&Shared, Result<(), String>) + Send + 'static) {
    let s = s.clone();
    let file = picture::Shared(open.file);
    s.pending.fetch_add(1, Ordering::AcqRel);
    std::thread::spawn(move || {
        let _com = ComThread::enter();
        // Taken after entering, so it's gone again before this thread leaves.
        let file = file;
        done(&s, file.0.finish().map_err(|e| e.to_string()));
        s.pending.fetch_sub(1, Ordering::AcqRel);
    });
}

/// Throws away a file that was opened and is no longer wanted.
fn discard(s: &Arc<Shared>, o: Opening) {
    let s = s.clone();
    s.pending.fetch_add(1, Ordering::AcqRel);
    std::thread::spawn(move || {
        drop(o.thread.join());
        remove(&o.path);
        s.pending.fetch_sub(1, Ordering::AcqRel);
    });
}

fn remove(path: &Path) {
    if let Err(e) = std::fs::remove_file(path) {
        log::debug!("{} wasn't removed: {e}", path.display());
    }
}
