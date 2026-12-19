//! Starts and supervises the `frameculprit-sensors` sidecar. If it crashes it is restarted with backoff;
//! if it can't run at all, FrameCulprit keeps working with OS-only data. Tuning commands go to its stdin.
//!
//! While tuning is on the sidecar is left out of the kill-on-close job: when FrameCulprit dies, Windows closes the
//! sidecar's stdin and it puts the hardware back to stock before exiting, which it couldn't do if the job killed
//! it first. Restarts close stdin first for the same reason.

use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use frameculprit_core::model::SensorsState;
use frameculprit_core::protocol::{self, PROTOCOL_VERSION, SidecarMessage, parse_line};
use frameculprit_core::snapshot::{SensorFeed, TuningEvents};

/// No console at all (CREATE_NO_WINDOW would still start a hidden conhost.exe). Piped stdio keeps working.
const DETACHED_PROCESS: u32 = 0x0000_0008;
const EXE_NAME: &str = "frameculprit-sensors.exe";
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// A sidecar that ran this long before dying is considered healthy, so backoff resets.
const HEALTHY_RUN: Duration = Duration::from_secs(30);
/// How long a stopping sidecar gets to put tuning back to stock and exit before it's killed.
const GRACE: Duration = Duration::from_secs(3);
/// How many different kinds of unreadable line are logged per run of the sidecar.
const MAX_UNREADABLE_KINDS: usize = 8;
/// Commands waiting to be written to the sidecar. Tuning sends one a second, so this is seconds of backlog.
const QUEUE: usize = 8;
/// This many commands in a row that found the queue full mean the sidecar has stopped reading: it is replaced.
const HUNG_AFTER: u32 = 5;

/// Commands on their way to the sidecar's stdin. A thread of its own does the writing, so sending never waits on
/// a sidecar that has stopped reading: callers hold locks the collector and the window need.
struct CommandQueue {
    tx: SyncSender<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum Queued {
    Yes,
    /// The writer is still busy with earlier commands.
    Full,
    /// The pipe is closed: the sidecar is gone.
    Closed,
}

impl CommandQueue {
    /// Closing the queue (dropping it) closes `stdin` once the writer has nothing left to write, which is how the
    /// sidecar is told to put tuning back to stock and exit.
    fn start(mut stdin: impl Write + Send + 'static) -> Self {
        let (tx, rx) = sync_channel::<String>(QUEUE);
        let spawned = thread::Builder::new().name("sensors-stdin".into()).spawn(move || {
            for line in rx {
                if stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        if let Err(e) = spawned {
            // Without the thread the receiver is gone, so every command reports `Closed`.
            log::warn!(target: "sensors", "no thread for commands to the sensor helper: {e}");
        }
        Self { tx }
    }

    fn push(&self, line: String) -> Queued {
        match self.tx.try_send(line) {
            Ok(()) => Queued::Yes,
            Err(TrySendError::Full(_)) => Queued::Full,
            Err(TrySendError::Disconnected(_)) => Queued::Closed,
        }
    }
}

pub struct Sidecar {
    feed: Arc<Mutex<SensorFeed>>,
    child: Arc<Mutex<Option<Child>>>,
    stdin: Arc<Mutex<Option<CommandQueue>>>,
    no_driver: Arc<AtomicBool>,
    /// Tuning is on: keep the sidecar out of the kill-on-close job.
    tuning: Arc<AtomicBool>,
    restart_requested: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    /// Commands in a row that found the queue full.
    unsent: AtomicU32,
    /// A sidecar that stopped reading was killed, so it never put anything back to stock.
    killed_hung: AtomicBool,
}

impl Sidecar {
    pub fn start(no_driver: bool, tuning: bool) -> Self {
        let sidecar = Self {
            feed: Arc::default(),
            child: Arc::default(),
            stdin: Arc::default(),
            no_driver: Arc::new(AtomicBool::new(no_driver)),
            tuning: Arc::new(AtomicBool::new(tuning)),
            restart_requested: Arc::default(),
            stopped: Arc::default(),
            unsent: AtomicU32::new(0),
            killed_hung: AtomicBool::new(false),
        };

        let ctx = Supervisor {
            feed: sidecar.feed.clone(),
            child: sidecar.child.clone(),
            stdin: sidecar.stdin.clone(),
            no_driver: sidecar.no_driver.clone(),
            tuning: sidecar.tuning.clone(),
            restart: sidecar.restart_requested.clone(),
            stopped: sidecar.stopped.clone(),
        };
        thread::Builder::new()
            .name("sensors-supervisor".into())
            .spawn(move || supervise(ctx))
            .expect("spawn sensors supervisor");

        sidecar
    }

    pub fn feed(&self) -> SensorFeed {
        self.feed.lock().map(|f| f.clone()).unwrap_or_default()
    }

    /// The tuning events since the last call.
    pub fn take_tuning_events(&self) -> TuningEvents {
        self.feed.lock().map(|mut f| std::mem::take(&mut f.tuning_events)).unwrap_or_default()
    }

    /// Queues one command for the sidecar's stdin and returns at once. False when no sidecar is running or it
    /// isn't reading its commands. One that keeps not reading is killed, and the supervisor starts a new one.
    pub fn send(&self, cmd: &protocol::Command) -> bool {
        let queued = match self.stdin.lock() {
            Ok(guard) => match guard.as_ref() {
                Some(queue) => queue.push(protocol::command_line(cmd)),
                None => return false,
            },
            Err(_) => return false,
        };
        match queued {
            Queued::Yes => {
                self.unsent.store(0, Ordering::SeqCst);
                true
            }
            Queued::Closed => false,
            Queued::Full => {
                if self.unsent.fetch_add(1, Ordering::SeqCst) + 1 >= HUNG_AFTER {
                    self.unsent.store(0, Ordering::SeqCst);
                    log::warn!(target: "sensors", "the sensor helper stopped reading its commands; replacing it");
                    self.killed_hung.store(true, Ordering::SeqCst);
                    if let Ok(mut stdin) = self.stdin.lock() {
                        stdin.take();
                    }
                    // No waiting here: the supervisor sees the pipe close and starts a new sidecar.
                    if let Ok(mut child) = self.child.lock()
                        && let Some(child) = child.as_mut()
                    {
                        let _ = child.kill();
                    }
                }
                false
            }
        }
    }

    /// Whether a sidecar that stopped reading was killed since the last call. It never put anything back to stock,
    /// so tuning resets everything through the new one.
    pub fn take_killed_hung(&self) -> bool {
        self.killed_hung.swap(false, Ordering::SeqCst)
    }

    /// Restarts the sidecar with or without the kernel driver.
    pub fn set_no_driver(&self, no_driver: bool) {
        if self.no_driver.swap(no_driver, Ordering::SeqCst) != no_driver {
            self.restart_requested.store(true, Ordering::SeqCst);
            self.stop_child();
        }
    }

    /// Tuning was turned on or off: restart the sidecar in or out of the job.
    pub fn set_tuning(&self, on: bool) {
        if self.tuning.swap(on, Ordering::SeqCst) != on {
            self.restart_requested.store(true, Ordering::SeqCst);
            self.stop_child();
        }
    }

    /// Stops the sidecar for good (used when handing over to an elevated copy of FrameCulprit).
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.stop_child();
    }

    /// Closes stdin, so the sidecar puts tuning back to stock and exits, and kills it if it hasn't after
    /// [`GRACE`].
    fn stop_child(&self) {
        if let Ok(mut stdin) = self.stdin.lock() {
            stdin.take();
        }
        let deadline = Instant::now() + GRACE;
        loop {
            let Ok(mut guard) = self.child.lock() else { return };
            let Some(child) = guard.as_mut() else { return };
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                return;
            }
            drop(guard);
            thread::sleep(Duration::from_millis(50));
        }
    }
}

struct Supervisor {
    feed: Arc<Mutex<SensorFeed>>,
    child: Arc<Mutex<Option<Child>>>,
    stdin: Arc<Mutex<Option<CommandQueue>>>,
    no_driver: Arc<AtomicBool>,
    tuning: Arc<AtomicBool>,
    restart: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}

fn sidecar_path() -> Option<PathBuf> {
    // Tauri places external binaries next to the app executable, both in dev and when installed.
    Some(std::env::current_exe().ok()?.parent()?.join(EXE_NAME))
}

fn set_state(feed: &Mutex<SensorFeed>, state: SensorsState, message: Option<&str>) {
    if let Ok(mut f) = feed.lock() {
        f.state = state;
        f.message = message.map(str::to_owned);
    }
}

fn supervise(ctx: Supervisor) {
    let Supervisor { feed, child: child_slot, stdin: stdin_slot, no_driver, tuning, restart, stopped } = ctx;
    let mut backoff = Duration::from_secs(1);

    loop {
        if stopped.load(Ordering::SeqCst) {
            set_state(&feed, SensorsState::Unavailable, None);
            return;
        }

        let Some(path) = sidecar_path().filter(|p| p.exists()) else {
            set_state(
                &feed,
                SensorsState::Unavailable,
                Some(
                    "The sensor helper (frameculprit-sensors.exe) is missing. Reinstall FrameCulprit to restore temperatures.",
                ),
            );
            thread::sleep(MAX_BACKOFF);
            continue;
        };

        let mut cmd = Command::new(&path);
        cmd.args(["--interval-ms", "1000"])
            .stdin(Stdio::piped()) // the sidecar exits when this pipe closes, i.e. when FrameCulprit exits
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(DETACHED_PROCESS);
        if no_driver.load(Ordering::SeqCst) {
            cmd.arg("--no-driver");
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                set_state(&feed, SensorsState::Unavailable, Some(&format!("The sensor helper couldn't start: {e}")));
                thread::sleep(backoff);
                backoff = (backoff * 2).min(MAX_BACKOFF);
                continue;
            }
        };

        if !tuning.load(Ordering::SeqCst) {
            crate::win::job::adopt(&child);
        }
        let started = Instant::now();
        let stdout = child.stdout.take();
        if let Ok(mut slot) = stdin_slot.lock() {
            *slot = child.stdin.take().map(CommandQueue::start);
        }
        if let Ok(mut slot) = child_slot.lock() {
            *slot = Some(child);
        }

        if let Some(stdout) = stdout {
            // Each kind of unreadable line is logged once per run of the sidecar, so a line that fails every second
            // shows up in the log without filling it.
            let mut unreadable: Vec<String> = Vec::new();
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                match parse_line(&line) {
                    Ok(Some(msg)) => handle(&feed, msg),
                    Ok(None) => {}
                    Err(e) => {
                        let reason = e.to_string();
                        if unreadable.len() < MAX_UNREADABLE_KINDS && !unreadable.contains(&reason) {
                            let start: String = line.chars().take(160).collect();
                            log::warn!(target: "sensors", "a line from the sensor helper couldn't be read ({reason}): {start}");
                            unreadable.push(reason);
                        }
                    }
                }
            }
        }

        // EOF: the sidecar exited or was killed.
        if let Ok(mut slot) = stdin_slot.lock() {
            slot.take();
        }
        if let Ok(mut f) = feed.lock() {
            f.tuning_caps = None;
            // The last readings are stale from here on: show none rather than numbers that no longer move.
            f.sample = None;
        }
        if let Ok(mut slot) = child_slot.lock()
            && let Some(mut c) = slot.take()
        {
            let _ = c.kill();
            let _ = c.wait();
        }

        if stopped.load(Ordering::SeqCst) {
            continue;
        }
        if restart.swap(false, Ordering::SeqCst) {
            set_state(&feed, SensorsState::Restarting, None);
            backoff = Duration::from_secs(1);
            continue;
        }

        if started.elapsed() >= HEALTHY_RUN {
            backoff = Duration::from_secs(1);
        }
        set_state(&feed, SensorsState::Restarting, Some("The sensor helper stopped unexpectedly. Restarting it…"));
        thread::sleep(backoff);
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}

fn handle(feed: &Mutex<SensorFeed>, msg: SidecarMessage) {
    let Ok(mut f) = feed.lock() else { return };
    match msg {
        SidecarMessage::Hello(h) => {
            if h.protocol != PROTOCOL_VERSION {
                log::warn!(target: "sensors", "the sensor helper speaks protocol {}, this app expects {}", h.protocol, PROTOCOL_VERSION);
            }
            f.generation += 1;
            f.tuning_caps = None;
        }
        SidecarMessage::Inventory(inv) => f.inventory = Some(inv),
        SidecarMessage::TuningCaps(caps) => f.tuning_caps = Some(caps),
        SidecarMessage::Sample(s) => {
            if let Some(t) = &s.tuning {
                let e = &mut f.tuning_events;
                e.driver_reset |= t.driver_reset;
                e.watchdog |= t.watchdog;
                if t.error.is_some() {
                    e.error = t.error.clone();
                }
            }
            f.sample = Some(s);
            f.state = SensorsState::Running;
            f.message = None;
        }
        // LibreHardwareMonitor's hardware report, asked for with FRAMECULPRIT_LHM_REPORT.
        SidecarMessage::Log(l) if l.level == "report" => {
            log::info!(target: "sensors", "LibreHardwareMonitor report:
{}", l.message)
        }
        // Warnings and errors (tuning writes that failed, the watchdog) belong in the log file.
        SidecarMessage::Log(l) if matches!(l.level.as_str(), "warn" | "error") => {
            log::warn!(target: "sensors", "sidecar {}: {}", l.level, l.message)
        }
        SidecarMessage::Log(l) => debug_log(&format!("sidecar {}: {}", l.level, l.message)),
    }
}

fn debug_log(msg: &str) {
    log::debug!(target: "sensors", "{msg}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    /// A pipe nobody reads: every write waits until the test lets go.
    struct Stuck(Receiver<()>);

    impl Write for Stuck {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            let _ = self.0.recv();
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn unit_sending_never_waits_for_a_sidecar_that_stopped_reading() {
        let (release, held) = channel();
        let queue = CommandQueue::start(Stuck(held));
        let started = Instant::now();
        let results: Vec<Queued> = (0..QUEUE * 3).map(|i| queue.push(format!("{i}\n"))).collect();
        assert!(started.elapsed() < Duration::from_secs(1), "push returned at once every time");
        assert_eq!(results[0], Queued::Yes);
        assert_eq!(results.last(), Some(&Queued::Full), "a full queue is reported, not waited for");
        assert!(results.iter().filter(|r| **r == Queued::Yes).count() <= QUEUE + 1);
        // Let the writer fail: the pipe counts as closed from then on.
        drop(release);
        let deadline = Instant::now() + Duration::from_secs(5);
        while queue.push("x\n".into()) != Queued::Closed {
            assert!(Instant::now() < deadline, "the queue never noticed the closed pipe");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn unit_commands_reach_the_pipe_in_order() {
        struct Record(std::sync::mpsc::Sender<String>);
        impl Write for Record {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                let _ = self.0.send(String::from_utf8_lossy(bytes).into_owned());
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let (tx, rx) = channel();
        let queue = CommandQueue::start(Record(tx));
        assert_eq!(queue.push("a\n".into()), Queued::Yes);
        assert_eq!(queue.push("b\n".into()), Queued::Yes);
        drop(queue);
        let written: String = rx.iter().collect();
        assert_eq!(written, "a\nb\n", "everything queued is written before the pipe closes");
    }
}
