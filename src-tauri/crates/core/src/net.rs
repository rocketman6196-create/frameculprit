//! Network panel logic: ping statistics, total throughput, and which apps use the most bandwidth.
//!
//! FrameCulprit only sends traffic of its own when the user picks a server to ping (one small ICMP echo a
//! second). Throughput is read from the adapters' counters; per-app bandwidth from the kernel's network events
//! (ETW), which needs admin or "Performance Log Users".

use std::collections::{HashMap, HashSet, VecDeque};

use crate::footprint::ProcessInfo;
use crate::games::display_name_from_exe;
use crate::model::{NetApp, NetHog, NetView, PingState, PingView, Status};

/// Probes kept for loss, and shown in the sparkline.
pub const PROBES: usize = 60;
/// Ping is the average of this many recent replies.
const PING_WINDOW: usize = 10;
/// Jitter looks at this many recent probes.
const JITTER_WINDOW: usize = 30;
/// Statistics need this many probes before they mean anything.
const MIN_PROBES: usize = 5;
/// Per-app rates are averaged over this many seconds.
const RATE_WINDOW: usize = 5;
/// An app moving this much data (in either direction) is worth a warning while you play.
pub const HOG_MBPS: f32 = 8.0;
/// Apps listed under "Using the network".
const TOP_APPS: usize = 4;
const MBIT: f64 = 1_000_000.0 / 8.0;

/// Rolling ping results. `None` is a lost probe.
#[derive(Debug, Default)]
pub struct PingStats {
    probes: VecDeque<Option<f32>>,
}

impl PingStats {
    pub fn clear(&mut self) {
        self.probes.clear();
    }

    pub fn push(&mut self, rtt_ms: Option<f32>) {
        self.probes.push_back(rtt_ms);
        while self.probes.len() > PROBES {
            self.probes.pop_front();
        }
    }

    pub fn len(&self) -> usize {
        self.probes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.probes.is_empty()
    }

    /// Average of the last 10 replies.
    pub fn ping_ms(&self) -> Option<f32> {
        let recent: Vec<f32> = self.probes.iter().rev().take(PING_WINDOW).flatten().copied().collect();
        (!recent.is_empty()).then(|| recent.iter().sum::<f32>() / recent.len() as f32)
    }

    /// Mean change between consecutive replies (lost probes break the chain), over the last 30 probes.
    pub fn jitter_ms(&self) -> Option<f32> {
        if self.probes.len() < MIN_PROBES {
            return None;
        }
        let recent: Vec<Option<f32>> = self.probes.iter().rev().take(JITTER_WINDOW).copied().collect();
        let diffs: Vec<f32> = recent.windows(2).filter_map(|w| Some((w[0]? - w[1]?).abs())).collect();
        (!diffs.is_empty()).then(|| diffs.iter().sum::<f32>() / diffs.len() as f32)
    }

    /// Share of the last 60 probes that got no reply.
    pub fn loss_pct(&self) -> Option<f32> {
        if self.probes.len() < MIN_PROBES {
            return None;
        }
        let lost = self.probes.iter().filter(|p| p.is_none()).count();
        Some(lost as f32 / self.probes.len() as f32 * 100.0)
    }

    pub fn recent(&self) -> Vec<Option<f32>> {
        self.probes.iter().copied().collect()
    }
}

/// Connection quality: Good below 60 ms, 10 ms jitter and any loss; Poor from 120 ms, 25 ms jitter or 2% loss.
pub fn quality(ping: Option<f32>, jitter: Option<f32>, loss: Option<f32>) -> Option<Status> {
    let ping = ping?;
    let (jitter, loss) = (jitter.unwrap_or(0.0), loss.unwrap_or(0.0));
    Some(if ping >= 120.0 || jitter >= 25.0 || loss >= 2.0 {
        Status::Hot
    } else if ping >= 60.0 || jitter >= 10.0 || loss > 0.0 {
        Status::Warm
    } else {
        Status::Normal
    })
}

/// Builds the ping part of the panel.
pub fn ping_view(state: PingState, message: Option<String>, stats: &PingStats) -> PingView {
    let running = state == PingState::Running;
    let (ping, jitter, loss) =
        if running { (stats.ping_ms(), stats.jitter_ms(), stats.loss_pct()) } else { (None, None, None) };
    PingView {
        state,
        message,
        ping_ms: ping,
        jitter_ms: jitter,
        loss_pct: loss,
        status: quality(ping, jitter, loss),
        recent_ms: if running { stats.recent() } else { Vec::new() },
    }
}

/// What the network tracker reads each second.
pub struct NetInput<'a> {
    pub processes: &'a [ProcessInfo],
    /// Cumulative bytes in and out across physical adapters.
    pub adapter_bytes: Option<(u64, u64)>,
    pub dt_s: f64,
    /// Bytes received and sent per process since the last tick, or `None` without per-app data.
    pub per_pid: Option<&'a HashMap<u32, (u64, u64)>>,
    pub game_pid: Option<u32>,
    pub own: &'a HashSet<u32>,
}

#[derive(Debug, Default)]
pub struct NetTracker {
    prev_adapter: Option<(u64, u64)>,
    totals: VecDeque<(f32, f32)>,
    apps: HashMap<String, (String, VecDeque<(f32, f32)>)>,
    game: VecDeque<f32>,
}

impl NetTracker {
    /// Throughput and per-app rates; the ping part and permission message are filled in by the caller.
    pub fn tick(&mut self, input: &NetInput) -> NetView {
        let dt = input.dt_s.max(0.001);
        if let (Some((rx, tx)), Some((prx, ptx))) = (input.adapter_bytes, self.prev_adapter) {
            let down = rx.saturating_sub(prx) as f64 / MBIT / dt;
            let up = tx.saturating_sub(ptx) as f64 / MBIT / dt;
            push(&mut self.totals, (down as f32, up as f32), 3);
        }
        self.prev_adapter = input.adapter_bytes;
        let (down, up) = avg2(&self.totals).unzip();

        let mut top = Vec::new();
        let mut hogs = Vec::new();
        let mut game_mbps = None;
        if let Some(per_pid) = input.per_pid {
            let names: HashMap<u32, &str> = input.processes.iter().map(|p| (p.pid, p.name.as_str())).collect();
            let mut this_tick: HashMap<String, (String, f32, f32)> = HashMap::new();
            let mut game = 0f32;
            for (&pid, &(rx, tx)) in per_pid {
                if input.own.contains(&pid) {
                    continue;
                }
                let (d, u) = ((rx as f64 / MBIT / dt) as f32, (tx as f64 / MBIT / dt) as f32);
                if Some(pid) == input.game_pid {
                    game += d + u;
                    continue;
                }
                // Traffic from a process that already exited can't be named; leave it out.
                let Some(name) = names.get(&pid) else { continue };
                let e = this_tick.entry(name.to_ascii_lowercase()).or_insert_with(|| (name.to_string(), 0.0, 0.0));
                e.1 += d;
                e.2 += u;
            }
            if input.game_pid.is_some() {
                push(&mut self.game, game, RATE_WINDOW);
                game_mbps = Some(self.game.iter().sum::<f32>() / self.game.len() as f32);
            } else {
                self.game.clear();
            }

            // Every known app gets a sample this tick (zero if it was quiet), so averages decay.
            for (key, (_, h)) in self.apps.iter_mut() {
                let (d, u) = this_tick.get(key).map_or((0.0, 0.0), |t| (t.1, t.2));
                push(h, (d, u), RATE_WINDOW);
            }
            for (key, (name, d, u)) in this_tick {
                self.apps.entry(key).or_insert_with(|| {
                    let mut h = VecDeque::new();
                    h.push_back((d, u));
                    (name, h)
                });
            }
            self.apps.retain(|_, (_, h)| h.iter().any(|(d, u)| d + u > 0.0));

            let mut rates: Vec<NetApp> = self
                .apps
                .iter()
                .filter_map(|(key, (exe, h))| {
                    let (d, u) = avg2(h)?;
                    Some(NetApp { key: key.clone(), name: display_name_from_exe(exe), down_mbps: d, up_mbps: u })
                })
                .filter(|a| a.down_mbps + a.up_mbps >= 0.05)
                .collect();
            rates.sort_by(|a, b| (b.down_mbps + b.up_mbps).total_cmp(&(a.down_mbps + a.up_mbps)));
            hogs = rates
                .iter()
                .filter(|a| a.down_mbps.max(a.up_mbps) >= HOG_MBPS)
                .map(|a| NetHog {
                    key: Some(a.key.clone()),
                    name: a.name.clone(),
                    uploading: a.up_mbps > a.down_mbps,
                    mbps: a.down_mbps.max(a.up_mbps),
                })
                .collect();
            rates.truncate(TOP_APPS);
            top = rates;
        } else if let (Some(d), Some(u)) = (down, up) {
            // Without per-app data, a big total is still worth saying; game traffic alone is well under 1 Mbps.
            if d.max(u) >= HOG_MBPS {
                hogs.push(NetHog { key: None, name: "Something".into(), uploading: u > d, mbps: d.max(u) });
            }
        }

        NetView {
            ping: ping_view(PingState::Off, None, &PingStats::default()),
            down_mbps: down,
            up_mbps: up,
            per_app: input.per_pid.is_some(),
            per_app_message: None,
            top,
            hogs,
            game_mbps,
        }
    }
}

fn push<T>(q: &mut VecDeque<T>, v: T, keep: usize) {
    q.push_back(v);
    while q.len() > keep {
        q.pop_front();
    }
}

fn avg2(q: &VecDeque<(f32, f32)>) -> Option<(f32, f32)> {
    if q.is_empty() {
        return None;
    }
    let n = q.len() as f32;
    Some((q.iter().map(|v| v.0).sum::<f32>() / n, q.iter().map(|v| v.1).sum::<f32>() / n))
}

/// Accepts a host name, IPv4 or IPv6 address the user typed; anything else is rejected.
pub fn valid_host(host: &str) -> bool {
    let h = host.trim();
    !h.is_empty()
        && h.len() <= 253
        && h.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
        && !h.starts_with(['-', '.'])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(probes: &[Option<f32>]) -> PingStats {
        let mut s = PingStats::default();
        probes.iter().for_each(|p| s.push(*p));
        s
    }

    #[test]
    fn ping_jitter_and_loss() {
        let s = stats(&[Some(20.0), Some(24.0), None, Some(22.0), Some(26.0), Some(20.0)]);
        assert_eq!(s.ping_ms(), Some(22.4));
        // Pairs (newest first): 20/26 → 6, 26/22 → 4; 22/None and None/24 are skipped; 24/20 → 4.
        assert!((s.jitter_ms().unwrap() - 14.0 / 3.0).abs() < 1e-4);
        assert!((s.loss_pct().unwrap() - 100.0 / 6.0).abs() < 1e-4);
    }

    #[test]
    fn needs_a_few_probes_and_keeps_a_minute() {
        let s = stats(&[Some(20.0), Some(21.0)]);
        assert_eq!(s.ping_ms(), Some(20.5));
        assert_eq!(s.jitter_ms(), None);
        assert_eq!(s.loss_pct(), None);
        let s = stats(&vec![None; 70]);
        assert_eq!(s.len(), PROBES);
        assert_eq!(s.ping_ms(), None);
        assert_eq!(s.loss_pct(), Some(100.0));
    }

    #[test]
    fn quality_bands() {
        assert_eq!(quality(Some(18.0), Some(2.0), Some(0.0)), Some(Status::Normal));
        assert_eq!(quality(Some(70.0), Some(2.0), Some(0.0)), Some(Status::Warm));
        assert_eq!(quality(Some(18.0), Some(2.0), Some(1.7)), Some(Status::Warm), "any loss is felt");
        assert_eq!(quality(Some(18.0), Some(30.0), None), Some(Status::Hot));
        assert_eq!(quality(None, None, None), None);
    }

    #[test]
    fn ping_view_hides_numbers_unless_running() {
        let s = stats(&[Some(20.0); 10]);
        assert_eq!(ping_view(PingState::Running, None, &s).ping_ms, Some(20.0));
        let off = ping_view(PingState::Failed, Some("x".into()), &s);
        assert_eq!(off.ping_ms, None);
        assert!(off.recent_ms.is_empty());
    }

    fn p(pid: u32, name: &str) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: 0,
            name: name.into(),
            session_id: 1,
            create_time: 0,
            cpu_time: 0,
            private_working_set: 0,
            io_bytes: 0,
        }
    }

    #[test]
    fn totals_come_from_adapter_counters() {
        let mut t = NetTracker::default();
        let own = HashSet::new();
        let mut input = NetInput {
            processes: &[],
            adapter_bytes: Some((0, 0)),
            dt_s: 1.0,
            per_pid: None,
            game_pid: None,
            own: &own,
        };
        assert_eq!(t.tick(&input).down_mbps, None, "the first reading only sets the start");
        input.adapter_bytes = Some((12_500_000, 125_000)); // 100 Mbit down, 1 Mbit up in one second
        let v = t.tick(&input);
        assert_eq!(v.down_mbps, Some(100.0));
        assert_eq!(v.up_mbps, Some(1.0));
        assert!(!v.per_app);
        assert_eq!(v.hogs.len(), 1, "a big total is flagged even without per-app data");
        assert_eq!(v.hogs[0].key, None);
        assert!(!v.hogs[0].uploading);
    }

    #[test]
    fn per_app_rates_hogs_and_the_game() {
        let ps = [
            p(10, "OneDrive.exe"),
            p(11, "chrome.exe"),
            p(12, "chrome.exe"),
            p(20, "cs2.exe"),
            p(30, "frameculprit.exe"),
        ];
        let own = HashSet::from([30]);
        let mut t = NetTracker::default();
        let mut v = NetView::default();
        for _ in 0..5 {
            // OneDrive uploads 40 Mbit/s; Chrome's two processes download 1 Mbit/s together; the game 0.5 Mbit/s.
            let per_pid = HashMap::from([
                (10, (0u64, 5_000_000u64)),
                (11, (62_500, 0)),
                (12, (62_500, 0)),
                (20, (31_250, 31_250)),
                (30, (9_999_999, 0)),
                (99, (1_000_000, 0)), // exited before we could name it
            ]);
            v = t.tick(&NetInput {
                processes: &ps,
                adapter_bytes: None,
                dt_s: 1.0,
                per_pid: Some(&per_pid),
                game_pid: Some(20),
                own: &own,
            });
        }
        assert!(v.per_app);
        assert_eq!(v.game_mbps, Some(0.5));
        assert_eq!(v.top[0].key, "onedrive.exe");
        assert_eq!(v.top[0].up_mbps, 40.0);
        assert_eq!(v.top[1].name, "chrome");
        assert_eq!(v.top[1].down_mbps, 1.0);
        assert_eq!(v.top.len(), 2, "FrameCulprit, the game and unnamed traffic aren't listed");
        assert_eq!(
            v.hogs,
            vec![NetHog { key: Some("onedrive.exe".into()), name: "OneDrive".into(), uploading: true, mbps: 40.0 }]
        );

        // Once OneDrive goes quiet, its average decays and the warning goes.
        for _ in 0..5 {
            v = t.tick(&NetInput {
                processes: &ps,
                adapter_bytes: None,
                dt_s: 1.0,
                per_pid: Some(&HashMap::new()),
                game_pid: Some(20),
                own: &own,
            });
        }
        assert!(v.hogs.is_empty());
        assert!(v.top.is_empty());
    }

    #[test]
    fn validates_typed_hosts() {
        assert!(valid_host("dynamodb.ap-southeast-1.amazonaws.com"));
        assert!(valid_host("192.168.1.1"));
        assert!(valid_host("2606:4700:4700::1111"));
        assert!(!valid_host(""));
        assert!(!valid_host("-oops"));
        assert!(!valid_host("a b"));
        assert!(!valid_host("host;rm"));
    }
}
