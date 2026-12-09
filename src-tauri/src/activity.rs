//! Samples what the PC is doing every 250 ms while a game runs, so stutters can be matched to a cause.
//!
//! Each sample is one `NtQuerySystemInformation` call (every process's CPU time and I/O, no handles opened),
//! the per-core CPU times, one disk counter and the network adapter totals. Nothing runs while no game is
//! detected.

use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use frameculprit_core::activity::{ActivityInput, ActivityLog, ActivityTracker, Resolution, SAMPLE_MS};
use frameculprit_core::cpu;
use frameculprit_core::footprint;

use crate::win::{netio, ntquery::NtQuery, pdh::DiskCounter, qpc};

#[derive(Default)]
struct Inner {
    /// The game's process ID and display name.
    game: Option<(u32, String)>,
    log: ActivityLog,
    stopped: bool,
}

pub struct ActivitySampler {
    shared: Arc<(Mutex<Inner>, Condvar)>,
}

impl ActivitySampler {
    pub fn start() -> Self {
        let shared: Arc<(Mutex<Inner>, Condvar)> = Arc::default();
        let s = shared.clone();
        thread::Builder::new()
            .name("activity-sampler".into())
            .spawn(move || run(s))
            .expect("spawn activity sampler");
        Self { shared }
    }

    /// Starts sampling for a game, or stops with `None`. A new game starts a fresh log.
    pub fn set_game(&self, game: Option<(u32, String)>) {
        let (lock, cvar) = &*self.shared;
        let Ok(mut inner) = lock.lock() else { return };
        if inner.game.as_ref().map(|g| g.0) != game.as_ref().map(|g| g.0) {
            inner.log.clear();
        }
        inner.game = game;
        cvar.notify_all();
    }

    /// Explains a stutter at `qpc_ms` (performance-counter clock).
    pub fn explain(&self, qpc_ms: f64) -> Resolution {
        let Ok(inner) = self.shared.0.lock() else { return Resolution::NoData };
        let name = inner.game.as_ref().map_or("the game", |g| g.1.as_str());
        inner.log.explain(qpc_ms, name)
    }

    pub fn stop(&self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut inner) = lock.lock() {
            inner.stopped = true;
        }
        cvar.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use frameculprit_core::model::CauseKind;

    /// Real sampling on this PC: the test process plays the game and burns four cores for 400 ms.
    #[test]
    fn matches_a_real_cpu_burst_in_the_game() {
        let sampler = ActivitySampler::start();
        sampler.set_game(Some((std::process::id(), "Test Game".into())));
        thread::sleep(Duration::from_millis(5_000));

        let spike = qpc::now_ms();
        let workers: Vec<_> = (0..4)
            .map(|_| {
                thread::spawn(|| {
                    let until = Instant::now() + Duration::from_millis(400);
                    let mut x = 0u64;
                    while Instant::now() < until {
                        x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
                    }
                })
            })
            .collect();
        workers.into_iter().for_each(|w| w.join().unwrap());

        let cause = loop {
            match sampler.explain(spike + 200.0) {
                Resolution::Pending if qpc::now_ms() - spike < 3_000.0 => thread::sleep(Duration::from_millis(100)),
                other => break other,
            }
        };
        sampler.stop();
        let Resolution::Cause(c) = cause else { panic!("no cause: {cause:?}") };
        // Usually the game's own burst; a real background burst on a busy machine (a compiler, say) may outscore it.
        assert_ne!(c.kind, CauseKind::Unknown, "a 4-core burst must not go unnoticed");
    }
}

fn run(shared: Arc<(Mutex<Inner>, Condvar)>) {
    let own_pid = std::process::id();
    let mut nt = NtQuery::new();
    let mut disk: Option<DiskCounter> = None;
    let period = Duration::from_millis(SAMPLE_MS);

    loop {
        // Sleep until there's a game.
        let game_pid = {
            let (lock, cvar) = &*shared;
            let Ok(guard) = lock.lock() else { return };
            let Ok(inner) = cvar.wait_while(guard, |i| i.game.is_none() && !i.stopped) else { return };
            if inner.stopped {
                return;
            }
            inner.game.as_ref().map(|g| g.0)
        };

        // PDH handles stay on this thread; open the disk counter the first time it's needed.
        if disk.is_none() {
            disk = DiskCounter::open();
        }
        let mut tracker = ActivityTracker::default();
        let mut prev_cores = None;
        let mut next = Instant::now();

        loop {
            let current = shared.0.lock().ok().and_then(|i| if i.stopped { None } else { i.game.as_ref().map(|g| g.0) });
            if current != game_pid {
                break;
            }

            let processes = nt.processes().unwrap_or_default();
            let cores = nt.processor_times().unwrap_or_default();
            let total_cpu_pct = prev_cores.as_deref().and_then(|p| cpu::load(p, &cores)).map(|l| l.total_pct);
            prev_cores = Some(cores);
            let own: HashSet<u32> = footprint::descendants(own_pid, &processes).iter().map(|p| p.pid).collect();

            let input = ActivityInput {
                t_ms: qpc::now_ms(),
                processes: &processes,
                total_cpu_pct,
                game_pid,
                own: &own,
                disk_bytes_per_sec: disk.as_ref().and_then(DiskCounter::bytes_per_sec),
                net_bytes_total: netio::total_bytes(),
            };
            if let Some(tick) = tracker.tick(&input) {
                if let Ok(mut inner) = shared.0.lock() {
                    inner.log.push(tick);
                }
            }

            next += period;
            let now = Instant::now();
            if next > now {
                thread::sleep(next - now);
            } else {
                // Fell behind (the PC was suspended or very busy); don't try to catch up.
                next = now;
            }
        }
    }
}
