//! Pings the server the user chose, once a second. With no server chosen this thread sleeps and FrameCulprit
//! sends nothing.

use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use frameculprit_core::model::{PingState, PingView};
use frameculprit_core::net::{PingStats, ping_view};

use crate::win::icmp::Icmp;

const INTERVAL: Duration = Duration::from_secs(1);
const TIMEOUT_MS: u32 = 1000;
/// Look the address up again this often, in case the server moved.
const RESOLVE_EVERY: Duration = Duration::from_secs(600);
const RETRY_AFTER: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Inner {
    target: Option<String>,
    generation: u64,
    state: PingState,
    message: Option<String>,
    stats: PingStats,
    stopped: bool,
}

pub struct Pinger {
    shared: Arc<(Mutex<Inner>, Condvar)>,
}

impl Pinger {
    pub fn start() -> Self {
        let shared: Arc<(Mutex<Inner>, Condvar)> = Arc::default();
        let s = shared.clone();
        thread::Builder::new().name("ping".into()).spawn(move || run(s)).expect("spawn ping");
        Self { shared }
    }

    /// Starts pinging `host`, or stops with `None`.
    pub fn set_target(&self, host: Option<String>) {
        let (lock, cvar) = &*self.shared;
        let Ok(mut i) = lock.lock() else { return };
        if i.target == host {
            return;
        }
        i.target = host;
        i.generation += 1;
        i.stats.clear();
        i.state = if i.target.is_some() { PingState::Resolving } else { PingState::Off };
        i.message = None;
        cvar.notify_all();
    }

    pub fn view(&self) -> PingView {
        let Ok(i) = self.shared.0.lock() else { return PingView::default() };
        ping_view(i.state, i.message.clone(), &i.stats)
    }

    pub fn stop(&self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut i) = lock.lock() {
            i.stopped = true;
            i.generation += 1;
        }
        cvar.notify_all();
    }
}

fn set(shared: &(Mutex<Inner>, Condvar), generation: u64, state: PingState, message: Option<String>) {
    if let Ok(mut i) = shared.0.lock() {
        if i.generation == generation {
            i.state = state;
            i.message = message;
        }
    }
}

/// Sleeps until `d` passes or the target changes. Returns `false` if it changed.
fn wait(shared: &(Mutex<Inner>, Condvar), generation: u64, d: Duration) -> bool {
    let (lock, cvar) = shared;
    let Ok(guard) = lock.lock() else { return false };
    let Ok((guard, _)) = cvar.wait_timeout_while(guard, d, |i| i.generation == generation && !i.stopped) else {
        return false;
    };
    guard.generation == generation && !guard.stopped
}

fn resolve(host: &str) -> Result<Ipv4Addr, String> {
    let addrs: Vec<IpAddr> = (host, 0)
        .to_socket_addrs()
        .map_err(|_| format!("Couldn't find {host}. Check the name and your connection."))?
        .map(|a| a.ip())
        .collect();
    addrs
        .iter()
        .find_map(|a| match a {
            IpAddr::V4(v4) => Some(*v4),
            IpAddr::V6(_) => None,
        })
        .ok_or_else(|| "This server only has an IPv6 address, which FrameCulprit can't ping yet.".into())
}

fn run(shared: Arc<(Mutex<Inner>, Condvar)>) {
    let Some(icmp) = Icmp::open() else { return };
    loop {
        let (host, generation) = {
            let (lock, cvar) = &*shared;
            let Ok(guard) = lock.lock() else { return };
            let Ok(i) = cvar.wait_while(guard, |i| i.target.is_none() && !i.stopped) else { return };
            if i.stopped {
                return;
            }
            (i.target.clone().unwrap_or_default(), i.generation)
        };

        let addr = match resolve(&host) {
            Ok(a) => a,
            Err(msg) => {
                set(&shared, generation, PingState::Failed, Some(msg));
                wait(&shared, generation, RETRY_AFTER);
                continue;
            }
        };
        set(&shared, generation, PingState::Running, None);

        let resolved_at = Instant::now();
        let mut next = Instant::now();
        while resolved_at.elapsed() < RESOLVE_EVERY {
            let rtt = icmp.echo(addr, TIMEOUT_MS);
            match shared.0.lock() {
                Ok(mut i) if i.generation == generation => i.stats.push(rtt),
                _ => break,
            }
            next += INTERVAL;
            let left = next.saturating_duration_since(Instant::now());
            if !wait(&shared, generation, left) {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pings_localhost_and_stops() {
        let p = Pinger::start();
        assert_eq!(p.view().state, PingState::Off);
        p.set_target(Some("127.0.0.1".into()));
        std::thread::sleep(Duration::from_millis(2_500));
        let v = p.view();
        assert_eq!(v.state, PingState::Running);
        assert!(v.ping_ms.is_some());
        assert!(v.recent_ms.len() >= 2);
        p.set_target(None);
        assert_eq!(p.view().state, PingState::Off);
        assert!(p.view().recent_ms.is_empty());
        p.stop();
    }

    #[test]
    fn unknown_hosts_fail_with_a_reason() {
        assert!(resolve("no-such-host.invalid").unwrap_err().contains("Couldn't find"));
        assert_eq!(resolve("127.0.0.1"), Ok(Ipv4Addr::LOCALHOST));
    }
}
